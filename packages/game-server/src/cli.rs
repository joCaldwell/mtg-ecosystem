use std::{
    fs::File,
    io::Read,
    net::SocketAddr,
    path::Path,
    time::{Duration, Instant},
};

fn read_private<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    if std::fs::symlink_metadata(path)
        .map_err(|_| "private input unavailable")?
        .file_type()
        .is_symlink()
    {
        return Err("private input must not be a symlink".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| "private input unavailable")?
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "private input unavailable")?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("private input exceeds limit".into());
    }
    mtg_contracts::strict_read(std::str::from_utf8(&bytes).map_err(|_| "invalid private input")?)
}

// Pretty-printed (sorted keys, one value per line) so two wire changes in
// different places merge without a conflict in the tracked snapshot.
fn schema() -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "protocol_version": crate::protocol::PROTOCOL_VERSION,
            "routes": crate::protocol::ROUTES,
            "command": crate::protocol::command_schema(),
            "stream": crate::protocol::stream_schema(),
            "submission": crate::protocol::submission_schema(),
            "execution": crate::protocol::execution_schema(),
            "manifest": crate::protocol::manifest_schema(),
            "resume": crate::protocol::resume_schema(),
            "draft_check_request": crate::protocol::draft_check_request_schema(),
            "draft_check": crate::protocol::draft_check_schema(),
            "payment_advice_request": crate::protocol::payment_advice_request_schema(),
            "payment_advice": crate::protocol::payment_advice_schema(),
            "autopilot_request": crate::protocol::autopilot_request_schema(),
            "autopilot": crate::protocol::autopilot_schema(),
            "presentation_descriptor": crate::protocol::presentation_descriptor_schema(),
            "client_config": crate::protocol::client_config_schema(),
        }))?
    );
    Ok(())
}

fn native_info() -> Result<(), Box<dyn std::error::Error>> {
    // Actual linked SQLite build options, not assumed Cargo feature names.
    // https://www.sqlite.org/pragma.html#pragma_compile_options
    let connection = rusqlite::Connection::open_in_memory()?;
    let mut statement = connection.prepare("PRAGMA compile_options")?;
    let mut options = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    options.sort();
    if options.is_empty() {
        return Err("SQLite compile option introspection unavailable".into());
    }
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({
            "engine_build_id": crate::ENGINE_BUILD.id,
            "server_build_id": crate::SERVER_BUILD_ID.as_str(),
            "rustc": crate::ENGINE_BUILD.rustc,
            "target": crate::ENGINE_BUILD.target,
            "profile": crate::ENGINE_BUILD.profile,
            "opt_level": crate::ENGINE_BUILD.opt_level,
            "rustflags": crate::ENGINE_BUILD.rustflags,
            "sqlite_version": rusqlite::version(),
            "sqlite_compile_options": options,
        }))?
    );
    Ok(())
}

async fn serve(
    root: &Path,
    address: SocketAddr,
    public: Option<(&Path, &str, &Path, &str)>,
) -> Result<(), Box<dyn std::error::Error>> {
    crate::delivery::OriginPolicy::new(address)?;
    if !address.ip().is_loopback() {
        return Err("only loopback hosting is supported".into());
    }
    let registry = crate::registry::MatchRegistry::open(root)?;
    let registered = registry.load_all_matches()?;
    let auth = registry.snapshot_auth()?;
    if registered.is_empty() {
        return Err("create an admitted match before serving".into());
    }
    let mut delivery = crate::delivery::Delivery::default();
    if let Some((bundle, bundle_hash, presentation, presentation_hash)) = public {
        delivery = crate::delivery::Delivery::load_bundle(bundle, bundle_hash, root)?;
        for item in &registered {
            delivery.add_presentation(presentation, presentation_hash, &item.catalog)?;
        }
    }
    let listener =
        crate::network::LimitedListener::new(tokio::net::TcpListener::bind(address).await?)?;
    let binary = std::env::current_exe()?;
    let mut processes = Vec::new();
    for item in &registered {
        let config = crate::process::SpawnConfig {
            expected_identity: crate::worker::WorkerIdentity {
                match_id: item.match_id.clone(),
                engine_build_id: item.metadata.engine_build_id.clone(),
                server_build_id: item.metadata.server_build_id.clone(),
                catalog_sha256: item.metadata.catalog_sha256.clone(),
                profile_sha256: item.metadata.profile_sha256.clone(),
            },
            binary: binary.clone(),
            directory: item.worker_directory.clone(),
            catalog: registry.match_path(&item.match_id)?.join("catalog.json"),
            config: None,
            automation: crate::policy::Automation::default(),
        };
        match crate::process::WorkerProcess::spawn(config.clone(), Duration::from_secs(120)).await {
            Ok(process) => processes.push((process, config)),
            Err(error) => {
                for (process, _) in processes {
                    let _ = process.shutdown(Duration::from_secs(5)).await;
                }
                return Err(error.into());
            }
        }
    }
    let mut hosted = Vec::new();
    let mut tasks = Vec::new();
    for (item, (process, config)) in registered.into_iter().zip(processes) {
        let manifest = crate::protocol::PublicManifest::new(
            item.match_id.clone(),
            item.catalog,
            &item.config,
        )?;
        let (broker, task) = crate::broker::Broker::start_recovering(process, config);
        tasks.push(task);
        hosted.push(crate::http::HostedMatch::new(
            auth.get(&item.match_id)
                .ok_or("missing capability verifier")?
                .clone(),
            manifest,
            broker,
        )?);
    }
    let host = crate::http::Host::with_delivery(hosted, delivery)?;
    let stopping = host.clone();
    let result = axum::serve(listener, host.clone().router_at(address)?)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            stopping.stop();
        })
        .await;
    host.stop();
    for mut task in tasks {
        if tokio::time::timeout(Duration::from_secs(125), &mut task)
            .await
            .is_err()
        {
            task.abort();
            let _ = task.await;
        }
    }
    drop(registry);
    result?;
    Ok(())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    mtg_core::install_build_identity(*crate::ENGINE_BUILD)?;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|a| a.to_str()) {
        Some("schema") if args.len() == 1 => schema(),
        Some("lifecycle-profile") if args.len() == 2 => {
            crate::lifecycle::profile_info(args[1].to_str().ok_or("invalid profile")?)
                .map_err(Into::into)
        }
        Some("lifecycle") if args.len() == 2 => tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?
            .block_on(crate::lifecycle::run(Path::new(&args[1])))
            .map_err(Into::into),
        Some("lifecycle-join") if args.len() == 2 => {
            crate::lifecycle::join(Path::new(&args[1])).map_err(Into::into)
        }
        Some("lifecycle-stop") if args.len() == 2 => {
            crate::lifecycle::stop(Path::new(&args[1])).map_err(Into::into)
        }
        Some("admit-client") if args.len() == 1 => crate::admission::run(),
        Some("catalog-service") if args.len() == 1 => {
            crate::catalog_service::run().map_err(Into::into)
        }
        Some("playable") if args.len() == 1 => crate::admission::playable(),
        Some("client-config-schema") if args.len() == 1 => {
            println!(
                "{}",
                serde_json::to_string(&crate::protocol::client_config_schema())?
            );
            Ok(())
        }
        Some("native-info") if args.len() == 1 => native_info(),
        Some("bootstrap-schema") if args.len() == 1 => {
            println!(
                "{}",
                serde_json::to_string_pretty(&crate::protocol::bootstrap_schema())?
            );
            Ok(())
        }
        Some("--worker") if (5..=6).contains(&args.len()) => {
            let automation =
                crate::policy::Automation::parse(args[4].to_str().ok_or("invalid automation")?)?;
            crate::ipc::run_child(
                Path::new(&args[1]),
                Path::new(&args[2]),
                args[3].to_str().ok_or("invalid match ID")?,
                automation,
                args.get(5).map(Path::new),
            )?;
            Ok(())
        }
        Some("create") if args.len() == 6 => {
            let id = args[2].to_str().ok_or("invalid match ID")?;
            let catalog = read_private(Path::new(&args[3]))?;
            let config = read_private(Path::new(&args[4]))?;
            let mut registry = crate::registry::MatchRegistry::open(Path::new(&args[1]))?;
            registry.create(
                id,
                &catalog,
                &config,
                Path::new(&args[5]),
                |directory, catalog, config| {
                    let worker = crate::worker::Worker::create(
                        directory,
                        catalog.clone(),
                        config.clone(),
                        id,
                        Instant::now(),
                    )?;
                    drop(worker);
                    Ok(())
                },
            )?;
            Ok(())
        }
        Some("export-seat") if args.len() == 7 => {
            let registry = crate::registry::MatchRegistry::open(Path::new(&args[1]))?;
            registry.export_seat(
                args[2].to_str().ok_or("invalid match ID")?,
                args[3].to_str().ok_or("invalid seat")?.parse()?,
                args[4].to_str().ok_or("invalid origin")?,
                Path::new(&args[5]),
                Path::new(&args[6]),
            )?;
            Ok(())
        }
        Some("rotate") if args.len() == 5 => {
            let mut registry = crate::registry::MatchRegistry::open(Path::new(&args[1]))?;
            registry.rotate(
                args[2].to_str().ok_or("invalid match ID")?,
                args[3].to_str().ok_or("invalid seat")?.parse()?,
                Path::new(&args[4]),
            )?;
            Ok(())
        }
        Some("revoke") if args.len() == 4 => {
            let mut registry = crate::registry::MatchRegistry::open(Path::new(&args[1]))?;
            registry.revoke(
                args[2].to_str().ok_or("invalid match ID")?,
                args[3].to_str().ok_or("invalid seat")?.parse()?,
            )?;
            Ok(())
        }
        Some("serve") if args.len() == 3 => {
            let address = args[2].to_str().ok_or("invalid bind address")?.parse()?;
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?
                .block_on(serve(Path::new(&args[1]), address, None))
        }
        Some("serve-client") if args.len() == 7 => {
            let address = args[2].to_str().ok_or("invalid bind address")?.parse()?;
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?
                .block_on(serve(
                    Path::new(&args[1]),
                    address,
                    Some((
                        Path::new(&args[3]),
                        args[4].to_str().ok_or("invalid digest")?,
                        Path::new(&args[5]),
                        args[6].to_str().ok_or("invalid digest")?,
                    )),
                ))
        }
        _ => Err("usage: mtg-server schema | playable | bootstrap-schema | client-config-schema | native-info | export-seat ROOT ID SEAT ORIGIN ISSUED_FILE OUTPUT | create ROOT ID CATALOG CONFIG ISSUED_FILE | serve ROOT LOOPBACK:PORT | serve-client ROOT LOOPBACK:PORT BUNDLE BUNDLE_SHA256 PRESENTATION ARTIFACT_MANIFEST_SHA256 | rotate ROOT ID SEAT ISSUED_FILE | revoke ROOT ID SEAT".into()),
    }
}

//! Admission, auth capabilities, bulk provenance, HTTP/origin delivery, IPC framing, network limits and view deltas.
mod admission {
    use mtg_core::match_profile;
    use mtg_server::admission::*;

    fn request(profile: &str) -> AdmissionRequest {
        let p = match_profile(profile).unwrap();
        AdmissionRequest {
            version: 1,
            operation: "admit".into(),
            profile: profile.into(),
            engine_build_id: mtg_server::ENGINE_BUILD.id.into(),
            server_build_id: mtg_server::SERVER_BUILD_ID.clone(),
            catalog_sha256: p.catalog_sha256.clone(),
            format: mtg_contracts::format::FormatId::of_fixed_profiles(),
            decks: p.decks.clone().map(|deck| SeatDeck {
                commanders: deck.commanders,
                cards: deck.cards,
                sideboard: Vec::new(),
                fill: false,
            }),
        }
    }
    fn verdicts(response: AdmissionResponse) -> Option<Vec<bool>> {
        match response {
            AdmissionResponse::Answered { seats, .. } => Some(
                seats
                    .iter()
                    .map(|seat| matches!(seat, SeatAnswer::Admitted { .. }))
                    .collect(),
            ),
            _ => None,
        }
    }
    #[test]
    fn exact_hosted_decks_and_identity_fences() {
        let profile = "commander-foundations-v1";
        assert_eq!(verdicts(admit(request(profile))), Some(vec![true; 4]));
        let mut changed = request(profile);
        changed.engine_build_id.push('0');
        assert_eq!(verdicts(admit(changed)), None);
        let mut changed = request(profile);
        changed.decks[1].cards[0].count = 0;
        changed.decks[2].commanders = vec!["unknown".into()];
        assert_eq!(
            verdicts(admit(changed)),
            Some(vec![true, false, false, true])
        );
    }
}

mod auth {

    use mtg_server::auth::*;

    #[test]
    fn random_capabilities_are_seat_match_and_operator_scoped() {
        let (mut hashes, secrets) =
            CredentialHashes::issue("a123", mtg_core::Seating::of(4).unwrap()).unwrap();
        for (seat, token) in secrets.seats.iter().enumerate() {
            assert_eq!(hashes.authenticate_seat(token), Some(seat as u8));
            assert!(!hashes.authenticate_operator(token));
        }
        assert!(hashes.authenticate_operator(&secrets.operator));
        assert!(hashes.authenticate_seat(&secrets.operator).is_none());
        let (other, _) =
            CredentialHashes::issue("b456", mtg_core::Seating::of(4).unwrap()).unwrap();
        for token in &secrets.seats {
            assert!(other.authenticate_seat(token).is_none());
        }
        let serialized = serde_json::to_string(&hashes).unwrap();
        for token in secrets
            .seats
            .iter()
            .chain(std::iter::once(&secrets.operator))
        {
            assert!(!serialized.contains(token));
        }
        let (rotated, new) = hashes.rotate(1).unwrap();
        assert!(rotated.authenticate_seat(&secrets.seats[1]).is_none());
        assert_eq!(rotated.authenticate_seat(&new), Some(1));
        assert_eq!(hashes.authenticate_seat(&secrets.seats[1]), Some(1));
        hashes.revoke(2).unwrap();
        assert!(hashes.authenticate_seat(&secrets.seats[2]).is_none());
        assert!(hashes.rotate(4).is_err());
        for token in [
            "",
            "secret",
            &"A".repeat(64),
            &"a".repeat(63),
            &"a".repeat(65),
        ] {
            assert!(hashes.authenticate_seat(token).is_none());
            assert!(!hashes.authenticate_operator(token));
        }
    }
}

mod bulk {
    use mtg_contracts::{
        Catalog,
        bulk_catalog::{BulkProvenance, write_provenance_canonical},
        sha256,
    };
    use mtg_server::bulk::*;
    use std::fs;

    #[test]
    fn bot_fill_replaces_only_excess_copies_with_basics() {
        use mtg_contracts::{Color, DeckLimit};
        let pod = crate::support::pod_config();
        let mut cat = crate::support::fixture_catalog();
        let mut legal = pod.decks[0].clone();
        legal.cards.sort_by_key(|r| r.oracle_id.clone());
        let mut extra = legal.clone();
        let defs = &cat.definitions;
        let ox = defs.iter().position(|d| d.name == "Yoked Ox").unwrap();
        for row in &mut extra.cards {
            let card = cat.definition_by_oracle_id(&row.oracle_id).unwrap();
            match card.name.as_str() {
                "Yoked Ox" => row.count += 1,
                "Plains" => row.count -= 1,
                _ => (),
            }
        }
        let two = DeckLimit {
            block: 0,
            maximum: std::num::NonZeroU32::new(2),
        };
        for (limit, expected) in [(None, &legal), (Some(two), &extra)] {
            cat.definitions[ox].deck_limit = limit;
            let mut deck = extra.clone();
            fill_inspected(&cat, pod.format, &mut deck, &mut vec![], &[Color::W], &[]).unwrap();
            assert_eq!(&deck, expected);
        }
    }

    #[test]
    fn streaming_provenance_index_matches_bulk_attach() {
        let full = crate::support::fixture_catalog();
        let mut detached = full.clone();
        let sidecar = BulkProvenance::detach(&mut detached);
        let dir = std::env::temp_dir().join(format!("mtg-pidx-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let prov_path = dir.join("provenance.json");
        let mut prov_bytes = Vec::new();
        write_provenance_canonical(&full, &mut prov_bytes).unwrap();
        fs::write(&prov_path, &prov_bytes).unwrap();
        let prov_sha = sha256(&prov_bytes);

        let entries = scan_provenance_offsets(
            &prov_path,
            prov_bytes.len() as u64,
            &prov_sha,
            full.definitions.len(),
        )
        .unwrap();
        let index = ProvenanceIndex {
            provenance_bytes: prov_bytes.len() as u64,
            entries,
        };
        let mut subset = Catalog {
            definitions: detached.definitions.iter().step_by(2).cloned().collect(),
            ..detached.clone()
        };
        let mut expected = subset.clone();
        sidecar.attach_projection(&mut expected).unwrap();
        index
            .attach_projection(&dir, &mut subset, &detached)
            .unwrap();
        assert_eq!(subset, expected);

        let mut bad = prov_bytes.clone();
        bad[0] = b' ';
        fs::write(&prov_path, &bad).unwrap();
        assert!(
            scan_provenance_offsets(
                &prov_path,
                prov_bytes.len() as u64,
                &prov_sha,
                full.definitions.len()
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

mod delivery {
    use axum::http::{HeaderMap, Method, header};
    use mtg_contracts::sha256;
    use mtg_server::delivery::*;
    use std::fs;
    struct Scratch(crate::support::TempDir);
    impl Scratch {
        fn new() -> Self {
            Self(crate::support::TempDir::new("mtg-delivery"))
        }
        fn put(&self, name: &str, bytes: &[u8]) {
            fs::write(self.0.join(name), bytes).unwrap();
        }
    }
    #[test]
    fn origin_requires_exact_host_and_same_origin_and_rejects_rebinding() {
        let policy = OriginPolicy::new("127.0.0.1:18741".parse().unwrap()).unwrap();
        let mut h = HeaderMap::new();
        assert!(!policy.permits(&h));
        h.insert("host", "127.0.0.1:18741".parse().unwrap());
        assert!(policy.permits(&h));
        for origin in [
            "null",
            "https://evil.example",
            "http://localhost:18741",
            "http://127.0.0.1:18742",
        ] {
            h.insert("origin", origin.parse().unwrap());
            assert!(!policy.permits(&h));
        }
        h.insert("origin", "http://127.0.0.1:18741".parse().unwrap());
        assert!(policy.permits(&h));
        h.append("origin", "http://127.0.0.1:18741".parse().unwrap());
        assert!(!policy.permits(&h));
        h.remove("origin");
        h.insert("sec-fetch-site", "cross-site".parse().unwrap());
        assert!(!policy.permits(&h));
        h.remove("sec-fetch-site");
        h.insert("host", "evil.example:18741".parse().unwrap());
        assert!(!policy.permits(&h));
        for addr in ["0.0.0.0:123", "127.0.0.2:123", "127.0.0.1:0"] {
            assert!(OriginPolicy::new(addr.parse().unwrap()).is_err());
        }
        let p = OriginPolicy::new("[::1]:80".parse().unwrap()).unwrap();
        h.insert("host", "[::1]".parse().unwrap());
        h.insert("origin", "http://[::1]".parse().unwrap());
        assert!(p.permits(&h));
    }
    #[test]
    fn public_bundle_is_allowlisted_pinned_bounded_and_snapshotted() {
        let dir = Scratch::new();
        let registry = Scratch::new();
        fs::create_dir(dir.0.join("assets")).unwrap();
        dir.put("index.html", b"<html>public</html>");
        dir.put("assets/app.js", b"export {};");
        dir.put("operator.json", b"secret");
        let manifest = serde_json::json!({"bundle_version":1,"files":[{"path":"index.html","sha256":sha256(b"<html>public</html>")},{"path":"assets/app.js","sha256":sha256(b"export {};")}]});
        let bytes = serde_json::to_vec(&manifest).unwrap();
        dir.put("client-assets.json", &bytes);
        let loaded = Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).unwrap();
        for path in SPA_PATHS {
            assert!(loaded.response(path, &Method::GET).is_some());
        }
        for path in [
            "/operator.json",
            "/client-assets.json",
            "/assets/app.js.map",
            "/../operator.json",
            "/%2e%2e/operator.json",
            "/unknown",
        ] {
            assert!(loaded.response(path, &Method::GET).is_none());
        }
        assert_eq!(
            loaded
                .response("/assets/app.js", &Method::HEAD)
                .unwrap()
                .headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        dir.put("index.html", b"changed");
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).is_err());
        assert_eq!(&*loaded.assets["/"].bytes, b"<html>public</html>");
        dir.put("index.html", b"<html>public</html>");
        fs::remove_file(dir.0.join("assets/app.js")).unwrap();
        std::os::unix::fs::symlink(dir.0.join("operator.json"), dir.0.join("assets/app.js"))
            .unwrap();
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &registry.0).is_err());
        assert!(Delivery::load_bundle(&dir.0, &sha256(&bytes), &dir.0).is_err());
        assert!(pinned(&dir.0.join("operator.json"), &sha256(b"secret"), 2).is_err());
        for path in [
            "assets/../../secret.js",
            "assets/file.json",
            "assets/file.db",
            "assets/.env.js",
            "assets/file.js.map",
            "assets/file.svg",
            "catalog.json",
            "bootstrap.json",
        ] {
            assert!(media(path).is_none());
        }
    }
}

mod http {
    use axum::{
        Router,
        http::StatusCode,
        middleware::{self},
        routing::get,
    };
    use mtg_server::delivery::OriginPolicy;
    use mtg_server::http::*;

    use tokio::sync::watch;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn a_new_poll_replaces_the_held_one() {
        let owner = watch::Sender::new(0);
        let held = replaceable(&owner, std::future::pending());
        let next = replaceable(&owner, async { response(StatusCode::OK, "{}".into()) });
        let (held, next) = tokio::join!(held, next);
        assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(next.status(), StatusCode::OK);
    }
    #[tokio::test]
    async fn delivery_boundary_enforces_security_and_bounded_errors_over_http() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = Router::new()
            .route("/", get(|| async { response(StatusCode::OK, "{}".into()) }))
            .route(
                "/v1/read",
                get(|| async { response(StatusCode::OK, "{}".into()) }),
            )
            .fallback(|| async { failure(StatusCode::NOT_FOUND) })
            .layer(middleware::from_fn_with_state(
                OriginPolicy::new(address).unwrap(),
                browser_boundary,
            ));
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        for (target, host, origin, status) in [
            ("/", address.to_string(), None, 200),
            ("/", "rebind.invalid".into(), None, 403),
            ("/", address.to_string(), Some("null"), 403),
            ("/", address.to_string(), Some("http://evil.example"), 403),
            ("/%2e%2e/operator.json", address.to_string(), None, 400),
            ("/operator.json", address.to_string(), None, 404),
            ("/assets/no.js", address.to_string(), None, 404),
        ] {
            let mut connection = tokio::net::TcpStream::connect(address).await.unwrap();
            let extra = origin
                .map(|v| format!("Origin: {v}\r\n"))
                .unwrap_or_default();
            connection
                .write_all(
                    format!(
                        "GET {target} HTTP/1.1\r\nHost: {host}\r\n{extra}Connection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let mut raw = String::new();
            connection.read_to_string(&mut raw).await.unwrap();
            assert!(raw.starts_with(&format!("HTTP/1.1 {status}")), "{raw}");
            assert!(raw.contains("cache-control: no-store\r\n"));
            assert!(raw.contains("content-security-policy: default-src 'none'"));
            assert!(!raw.contains("access-control-allow-origin"));
            assert!(raw.contains("x-content-type-options: nosniff"));
            if status != 200 {
                assert!(raw.ends_with("{\"error\":\"request_failed\"}"));
            }
        }
        task.abort();
        let _ = task.await;
    }
}

mod ipc {

    use mtg_server::ipc::*;

    use std::io::{self, Read};

    #[test]
    fn framing_roundtrip_fragmentation_and_clean_eof() {
        let value = RequestFrame {
            ipc_version: 1,
            request_id: 1,
            command: WorkerCommand::Advance,
        };
        struct Fragments<'a>(&'a [u8]);
        impl Read for Fragments<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                let n = b.len().min(self.0.len()).min(1);
                b[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let bytes = encode(&value).unwrap();
        let mut input = Fragments(&bytes);
        assert_eq!(
            read_frame::<_, RequestFrame>(&mut input).unwrap(),
            Some(value)
        );
        assert_eq!(read_frame::<_, RequestFrame>(&mut input).unwrap(), None);
    }
    #[test]
    fn frame_limits_torn_data_duplicate_and_unknown_fields_reject() {
        for bytes in [
            vec![0],
            vec![0, 0, 0],
            vec![0, 0, 0, 2, b'{'],
            (MAX_FRAME_BYTES as u32 + 1).to_be_bytes().to_vec(),
            vec![0, 0, 0, 0],
        ] {
            assert!(read_frame::<_, RequestFrame>(&mut &bytes[..]).is_err());
        }
        for body in [
            br#"{"ipc_version":1,"request_id":1,"command":{"command":"advance"},"extra":true}"#
                .as_slice(),
            br#"{"ipc_version":1,"ipc_version":1,"request_id":1,"command":{"command":"advance"}}"#,
            br#"{"ipc_version":1,"request_id":1,"command":{"command":"advance","extra":true}}"#,
        ] {
            assert!(decode::<RequestFrame>(body).is_err());
        }
        assert!(encode(&"x".repeat(MAX_FRAME_BYTES)).is_err());
    }
}

mod network {
    use axum::serve::Listener;
    use mtg_server::network::*;
    use std::time::Duration;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn connection_lifetime_slots_bound_accept_and_release_on_drop() {
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = socket.local_addr().unwrap();
        let mut listener = LimitedListener::new(socket).unwrap();
        let mut clients = Vec::new();
        let mut accepted = Vec::new();
        for _ in 0..CONNECTION_LIMIT {
            clients.push(TcpStream::connect(address).await.unwrap());
            accepted.push(listener.accept().await.0);
        }
        clients.push(TcpStream::connect(address).await.unwrap());
        assert!(
            tokio::time::timeout(Duration::from_millis(20), listener.accept())
                .await
                .is_err()
        );
        accepted.pop();
        let (stream, _) = tokio::time::timeout(Duration::from_secs(1), listener.accept())
            .await
            .unwrap();
        assert_eq!(listener.slots.available_permits(), 0);
        drop(stream);
        assert_eq!(listener.slots.available_permits(), 1);
    }
}

pub(crate) mod views {

    use mtg_server::protocol::ViewChanges;
    use serde_json::Value;
    use serde_json::json;

    /// Applies changes the way a client does (protocol.rs `ViewChanges`).
    pub(crate) fn apply(base: &mut Value, changes: &ViewChanges) {
        let top = base.as_object_mut().unwrap();
        changes.remove.iter().for_each(|key| drop(top.remove(key)));
        top.extend(changes.set.clone());
        let view = top.get_mut("view").unwrap().as_object_mut().unwrap();
        changes
            .view_remove
            .iter()
            .for_each(|key| drop(view.remove(key)));
        view.extend(changes.view_set.clone());
        let rows = view.get_mut("objects").unwrap().as_array_mut().unwrap();
        rows.retain(|row| !changes.removed_objects.iter().any(|h| row["handle"] == **h));
        for row in &changes.objects {
            match rows.iter_mut().find(|old| old["handle"] == row["handle"]) {
                Some(old) => *old = row.clone(),
                None => rows.push(row.clone()),
            }
        }
        if let Some(order) = &changes.object_order {
            rows.sort_by_key(|row| order.iter().position(|h| row["handle"] == **h));
        }
    }

    #[test]
    fn a_live_full_view_carries_the_advance_events_and_its_resume_form_none() {
        let at = |turn: u32| json!({"view": {"viewer": 0, "turn": {"number": turn}}});
        let look = json!({"kind": "revealed", "player": 1, "from": {"zone": "hand", "owner": 1},
            "cards": ["oracle"], "looked": true});
        let events = vec![serde_json::from_value(look.clone()).unwrap()];
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let e = mtg_server::views::Encoded::view(
            Some(&at(1)),
            &at(2),
            &at(2).to_string(),
            "",
            Some(events),
        );
        let (wire, latest) = e
            .map(|e| {
                (
                    read(&e.wire.render().unwrap()),
                    read(&e.latest.render().unwrap()),
                )
            })
            .unwrap();
        assert!(wire["kind"] == "view_replaced" && wire["events"] == json!([look]));
        assert!(latest.get("events").is_none() && latest["observation"] == wire["observation"]);
        let none = mtg_server::views::Encoded::view(
            None,
            &at(2),
            &at(2).to_string(),
            "",
            Some(Vec::new()),
        )
        .unwrap();
        assert_eq!(read(&none.wire.render().unwrap())["events"], json!([]));
        let unknown =
            mtg_server::views::Encoded::view(None, &at(2), &at(2).to_string(), "", None).unwrap();
        assert!(
            read(&unknown.wire.render().unwrap())
                .get("events")
                .is_none()
        );
    }
}

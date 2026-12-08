// `/u/<handle>` (contract §18.5): a person's chosen name and banner, their
// Public decks and their comments on Public decks, nothing else. Playgroups
// and online status never show here (§19.1). Readable signed out.

import { lazy, Suspense, useEffect, useState } from "react";
import { api, ApiError, errorWords } from "../../api/reader.ts";
import type { PublicProfile } from "../../api/client.ts";
import { APP_TITLE, href, navigate, useScrollRestore } from "../../app/routes.ts";
import { useSession } from "../../app/Session.tsx";
import { useIsPhone } from "../../app/breakpoints.ts";
import { ago } from "../../domain/time.ts";
import { DeckArt, DeckCard, DeckThumbnail } from "../../mtg/index.ts";
import { EmptyState, ErrorPanel, Loading, Menu, type MenuItem, Tabs, Text, useToast } from "../../ui/index.ts";
import { Avatar, PostBody } from "../playgroups/post.tsx";
import { PublicShell } from "./PublicShell.tsx";
import styles from "./PublicProfilePage.module.css";

// Report and block ride in the shared-page dialogs chunk, fetched only for a signed-in reader.
const SafetyMenu = lazy(() => import("./SharedDialogs.tsx").then(m => ({ default: m.SafetyMenu })));

const joinedWords = (month: string) =>
  new Date(`${month}-01T00:00:00Z`).toLocaleDateString("en", { month: "long", year: "numeric", timeZone: "UTC" });

export function PublicProfilePage({ handle }: { handle: string }) {
  const [attempt, setAttempt] = useState(0);
  const [response, setResponse] = useState<{ key: string; profile: PublicProfile | "missing" | null; error: string | null } | null>(null);
  const key = JSON.stringify([handle, attempt]);
  const current = response?.key === key;
  const profile = current ? response.profile : null;
  const error = current ? response.error : null;
  useEffect(() => {
    let current = true;
    api.publicProfile(handle).then(
      r => current && setResponse({ key, profile: r.profile, error: null }),
      (e: unknown) => current && setResponse({ key, profile: e instanceof ApiError && e.status === 404 ? "missing" : null, error: e instanceof ApiError && e.status === 404 ? null : errorWords(e) }),
    );
    return () => { current = false; };
  }, [handle, attempt]);
  useEffect(() => {
    if (!profile && !error) return;
    document.title = error ? `Couldn't load this profile · ${APP_TITLE}`
      : profile === "missing" ? `There is no one with that handle · ${APP_TITLE}`
      : `${profile!.display_name} (${profile!.handle})`;
    // A cold load's head already carries this page's title, so restore the app's own.
    return () => { document.title = APP_TITLE; };
  }, [profile, error]);
  useScrollRestore(profile !== null);

  return (
    <PublicShell>
      {error ? <ErrorPanel heading="h1" title="Couldn't load this profile" onRetry={() => setAttempt(n => n + 1)}>{error}</ErrorPanel>
        : profile === null ? <Loading />
        : profile === "missing" ? <EmptyState heading="h1" icon="profile" title="There is no one with that handle" />
        : <Profile profile={profile} />}
    </PublicShell>
  );
}

function Profile({ profile }: { profile: PublicProfile }) {
  const { session } = useSession();
  const { toast } = useToast();
  const phone = useIsPhone(), size = phone ? "touch" : "sm";
  const [tab, setTab] = useState<"decks" | "comments">("decks");
  const hosted = session.mode === "hosted";
  const self = hosted && session.user?.handle === profile.handle;
  const count = profile.decks.length;
  const link = `${location.origin}${href({ page: "user", handle: profile.handle })}`;
  async function copyLink() {
    try { await navigator.clipboard.writeText(link); toast("Profile link copied."); } catch { toast(`Copy this link: ${link}`); }
  }
  const items: MenuItem[] = [
    { id: "copy", label: "Copy profile link", onSelect: () => void copyLink() },
    ...(self ? [{ id: "edit", label: "Edit profile", onSelect: () => navigate({ page: "settings" }, { hash: "profile" }) }] : []),
  ];
  return (
    <div className={styles.page}>
      <section className={styles.hero} aria-labelledby="profile-title">
        <DeckArt cards={profile.banner ? [profile.banner] : null} variant="feature" priority="high" named>
          <div className={styles.heroContent}>
            {profile.avatar && <span className={styles.face}><Avatar art={profile.avatar} /></span>}
            <div className={styles.name}>
              <h1 id="profile-title">{profile.display_name}</h1>
              <p className={styles.meta}>@{profile.handle} · joined {joinedWords(profile.joined)} · {count} public deck{count === 1 ? "" : "s"}</p>
            </div>
            <div className={styles.acts}>
              {/* Report and block for a signed-in reader on someone else's profile (§19). */}
              {hosted && session.user && !self
                ? <Suspense fallback={<Menu icon="more" label="More" variant="glass" size={size} align="end" items={items} />}>
                    <SafetyMenu handle={profile.handle} extra={items} variant="glass" size={size} />
                  </Suspense>
                : <Menu icon="more" label="More" variant="glass" size={size} align="end" items={items} />}
            </div>
          </div>
        </DeckArt>
      </section>
      <div className={styles.content}>
        <Tabs className={styles.tabs} value={tab} onChange={v => setTab(v as "decks" | "comments")}
          tabs={[{ id: "decks", label: `Decks · ${count}` }, { id: "comments", label: "Comments" }]} />
        {tab === "decks" ? (count === 0 ? <EmptyState icon="decks" title="No public decks yet" /> : (
          <ul className={styles.roster}>
            {profile.decks.map(d => <DeckCard key={d.slug} name={d.name} href={href({ page: "shared", slug: d.slug })}
              art={d.commander_art} identity={d.color_identity} category={d.category} count={d.card_count}
              commanders={d.commanders.join(" + ") || <Text tone="faint">none yet</Text>}
              lineage={d.parent && <>Fork of {d.parent.slug ? <a href={href({ page: "shared", slug: d.parent.slug })}>{d.parent.owner_handle}/{d.parent.name}</a> : `${d.parent.owner_handle}/${d.parent.name}`}</>} />)}
          </ul>
        )) : !profile.comments?.length ? <EmptyState icon="log" title="No comments on public decks" /> : (
          <ul className={styles.comments}>
            {profile.comments.map(c => <li key={c.id} className={styles.comment}>
              <a className={styles.deck} href={href({ page: "shared", slug: c.deck.slug, comments: true })}>
                <DeckThumbnail cards={c.deck.commander_art} className={styles.thumb} />
                <span className={styles.deckName}>{c.deck.name}</span>
                <span className={styles.when}>by @{c.deck.owner_handle} · <time dateTime={c.created_at}>{ago(c.created_at)}</time></span>
              </a>
              <p className={styles.body}><PostBody body={c.body} /></p>
            </li>)}
          </ul>
        )}
      </div>
    </div>
  );
}

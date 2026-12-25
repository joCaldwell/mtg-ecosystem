import type { SeatResume } from '@multiverse/game-server-sdk';
import opening from '../../../fixtures/foundations-opening/opening-seat0.json';
import { openingFixtureTable } from '../presentation/opening-fixture.ts';

// The exact fixture hash is checked before build. These
// assertions are only for immutable checked-in fixtures, never network/file input.
export const fixtureTable = openingFixtureTable(opening.resume as SeatResume);
const resume = opening.resume as SeatResume;
if (resume.state.status !== 'available' || !resume.state.observation.decision) throw new Error('Expected captured opening decision');
export const decisionGalleryFixture = {
  request: resume.state.observation.decision,
  context: resume.state.observation.decision_context,
  binding: { origin: 'fixture:foundations-opening', match: resume.match_id, seat: resume.viewer, incarnation: 0, revision: resume.next, token: resume.state.observation.decision.token },
  labels: fixtureTable.hand.map(card => ({ handle: card.inspectionId, name: card.name })),
  source: `${fixtureTable.sourceLabel} · native Worker seat-zero observation`,
};
// Deliberately omit the printed cards to exercise the documented text/identity fallback.
// This changes no observation or card fact and is labeled separately in the UI.
export const missingMetadataTable = {
  ...openingFixtureTable(opening.resume as SeatResume, []),
  title: 'Missing metadata fixture',
};

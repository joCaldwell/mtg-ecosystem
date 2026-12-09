// An agent's mark beside its name: a small square, the same ink as the words.
// Agents are told apart by words ("deckhelper for rowan"), not by a colour.

export function AgentGlyph({ className }: { className?: string }) {
  return (
    <svg className={className} viewBox="0 0 22 22" fill="none" aria-hidden="true" width="1em" height="1em">
      <rect x="3.5" y="3.5" width="15" height="15" rx="2.5" stroke="currentColor" strokeWidth="1.4" />
      <rect x="8" y="8" width="6" height="6" rx="1" fill="currentColor" />
    </svg>
  );
}

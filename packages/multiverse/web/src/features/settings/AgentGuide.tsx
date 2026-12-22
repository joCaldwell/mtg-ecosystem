import { useState } from "react";
import { href } from "../../app/routes.ts";
import { Button, Row, Stack, Tabs, Text } from "../../ui/index.ts";
import { CopyButton } from "./CopyButton.tsx";
import type { ClientId } from "./clients.tsx";
import styles from "./AgentConnectionCard.module.css";

const steps = [
  { id: "connect", label: "1. Connect" },
  { id: "ask", label: "2. Ask" },
  { id: "review", label: "3. Review" },
];

export function AgentGuide({ local, https, onSetup }: {
  local: boolean;
  https: boolean;
  onSetup: (id: ClientId) => void;
}) {
  const [step, setStep] = useState("connect");
  return <section id="agent-guide" aria-label="Agent guide" className={styles.guide}>
    <Tabs tabs={steps} value={step} onChange={setStep} aria-label="Agent guide steps" />
    <Stack gap={5} className={styles.guideBody} role="tabpanel" tabIndex={0} aria-label={steps.find(s => s.id === step)?.label}>
      {step === "connect" && <>
        <Text as="h3" weight="bold" size="lg">Bring your decks into the conversation</Text>
        <p>Ask “Which cards are slowing my deck down?” in your usual chat app. Once connected, an AI agent can look through your actual cards and suggest swaps without you having to paste a deck list.</p>
        <p>Connected apps can read your <strong>private decks</strong> and <a href="#about-you">About you</a> notes. Agents can edit Theorycrafted decks directly.</p>
        {local ? <p>Multiverse is running on this computer. Web chat apps can’t reach it. Under <strong>Client setup</strong>, choose an app that runs on this computer and follow its setup instructions.</p>
          : https ? <>
            <p>Choose your app for setup instructions. These apps use <strong>OAuth</strong>, which lets you sign in to Multiverse and approve access without creating an agent token.</p>
            <Row wrap>
              <Button size="sm" onClick={() => onSetup("chatgpt")}>ChatGPT setup</Button>
              <Button size="sm" onClick={() => onSetup("claude-ai")}>Claude.ai setup</Button>
              <Button size="sm" onClick={() => onSetup("gemini")}>Gemini setup</Button>
            </Row>
          </> : <p>Web chat apps need a public HTTPS address. For other apps, choose a connection method under <strong>Client setup</strong> and follow its setup instructions.</p>}
        <details className={styles.instructions} open={local}>
          <summary>{local ? "Using a personal token" : "Other apps and personal tokens"}</summary>
          <Stack gap={4}>
            <p>Under <strong>Client setup</strong>, select the connection method for your app. MCP is the standard it uses to talk to Multiverse. If it asks for a server URL, copy the address from its setup instructions.</p>
            <p>A token works like a password. If your app needs one, enter a label you’ll recognize under <strong>Agent tokens</strong> and choose <strong>Create token</strong>. Copy it before dismissing it. Use it only during setup, never in a chat message.</p>
          </Stack>
        </details>
      </>}
      {step === "ask" && <>
        <Text as="h3" weight="bold" size="lg">Try a question in your chat app</Text>
        <p>Start a new chat, enable the Multiverse connection and send this message. If the app asks to use a tool, check what it wants to do before approving.</p>
        <Prompt label="connection check">Use Multiverse to list my decks and their commanders. Don’t change anything.</Prompt>
        <p>Compare the reply with <a href={href({ page: "decks" })}>My decks</a>. If your decks don’t appear, refresh this page and look for a recent <strong>Last request</strong> from your app under Client setup. If there’s none, check the connection in that chat.</p>
        <Text as="h3" weight="bold" size="lg">Give the agent a goal</Text>
        <p>Replace [deck name] with a deck from the reply. Include your budget and any cards you want to keep.</p>
        <Prompt label="deck advice">Look at [deck name]. I run out of cards by turn five. Suggest three swaps for more card draw. Keep each new card under $5 and explain each cut. Leave the deck unchanged.</Prompt>
      </>}
      {step === "review" && <>
        <Text as="h3" weight="bold" size="lg">Decide what goes in the deck</Text>
        <p>When you like a suggestion, tell the agent which swaps you want. Check the status beside your deck’s name to see how changes work.</p>
        <p><strong>Paper.</strong> Agents need your approval to change the card list. Try “Send those swaps to Multiverse as a proposal.” Open <a href={href({ page: "inbox" })}>Inbox</a>, keep or skip each swap, then apply the changes you want.</p>
        <p><strong>Theorycrafted.</strong> Agents can edit the card list directly. For example, “Make just the first swap and leave my lands alone.” If you only want advice, say so in your message.</p>
        <p><strong>Archived.</strong> These decks are read-only.</p>
        <Text as="h3" weight="bold" size="lg">Between chats</Text>
        <p>Add your budget or house rules to <a href="#about-you">About you</a> so you don’t have to repeat them in each chat. See what an agent changed in <a href={href({ page: "activity" })}>Activity</a> and what it saved for later in <a href={href({ page: "memories" })}>Memories</a>.</p>
        <p>To stop access, {local ? "revoke the token" : "disconnect the app or revoke its token"} on this page.</p>
      </>}
    </Stack>
  </section>;
}

/** Keep the copyable message separate from instructions and credentials. */
function Prompt({ label, children }: { label: string; children: string }) {
  return <Row align="start" gap={5} className={styles.prompt}>
    <p>{children}</p><CopyButton label={label} text={children} />
  </Row>;
}

import Image from "next/image";
import { AsciiMasthead } from "@/components/ascii-field/ascii-masthead";
import { HeroDemo } from "@/components/demo/hero-demo";

const REPO = "https://github.com/dancrook1/nudge";

function Logo({ size }: { size: number }) {
  return (
    <a className="logo" href="#" aria-label="Nudge home">
      <svg width={size} height={size} aria-hidden><use href="#mark" /></svg>nudge
    </a>
  );
}

function Shot({ src, width, height, alt }: { src: string; width: number; height: number; alt: string }) {
  return <Image className="shot" src={`/shots/${src}`} width={width} height={height} alt={alt} />;
}

function Heading({ claim, follow, as: Tag = "h2", className = "h2" }: { claim: string; follow: string; as?: "h1" | "h2"; className?: string }) {
  return <Tag className={className}><span className="claim">{claim}</span><br /><span className="follow">{follow}</span></Tag>;
}

const MCP_TOOLS = [
  ["add_task", "Title, notes, a time and steps"],
  ["list_tasks", "Open tasks, soonest first"],
  ["update_task", "New title, notes, time or steps"],
  ["complete_task", "Marks it done"],
  ["complete_step", "Ticks off one step"],
] as const;

const KEYS = [
  ["⌘N", "Quick add", "From anywhere in the window"],
  ["j k", "Move", "Arrow keys work too"],
  ["x", "Done", "Press again to undo"],
  ["s", "Snooze", "1 to 4 for presets"],
  ["⏎", "Edit", "A time at the end reschedules"],
  ["⌘⏎", "Steps", "Open or close a task"],
  ["⌘⌫", "Delete", "⌘Z brings it back for 10s"],
  ["⌘1 ⌘2", "Tasks or notes", "Two tabs, nothing else"],
] as const;

const OUT_OF_SCOPE = [
  "Accounts, sync or sharing",
  "Projects, tags or priorities",
  "Recurring tasks",
  "Calendar views",
  "Rich text in notes",
  "Agents deleting your tasks",
];

export default function Home() {
  return (
    <>
      <svg width="0" height="0" style={{ position: "absolute" }} aria-hidden>
        <symbol id="mark" viewBox="0 0 22 22">
          <path d="M2.75 5.25h11M8.25 10.75h11M2.75 16.25h11" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" fill="none" />
        </symbol>
      </svg>

      <div className="nav-dock">
        <div className="wrap">
          <header className="nav">
            <Logo size={22} />
            <nav className="nav-links">
              <a href="#quick-add">Quick add</a>
              <a href="#agents">Agents</a>
              <a href="#scope">What it won&apos;t do</a>
            </nav>
            <a className="pill pill-primary" href={REPO}>Get it on GitHub ›</a>
          </header>
        </div>
      </div>

      <AsciiMasthead>
        <div className="wrap">
          <main>
            <div className="hero">
              <div className="hero-copy" data-calm>
                <h1 className="h1 hero-h1">Write it down.<br />Nudge will remember.</h1>
                <p className="lead">
                  A small to-do list that lives on your Mac. Type &quot;renew the domain fri 10am&quot; and it reminds you on Friday at 10.
                  <br />Claude Code and Codex can add to it too.
                </p>
                <div className="actions">
                  <a className="pill pill-primary" href="#install">Build it from source ›</a>
                  <a className="pill pill-link" href="#agents">How agents use it →</a>
                </div>
                <p className="meta">macOS 13 or later · No account · Nothing leaves your Mac</p>
              </div>
              <HeroDemo />
            </div>
          </main>
        </div>
      </AsciiMasthead>

      <section id="quick-add">
        <div className="wrap split">
          <div className="copy">
            <p className="label">01 · quick add</p>
            <Heading claim="Type it the way you'd say it" follow="End it with a time" />
            <p className="body">Nudge reads the time off the end of what you type and shows it before you press return. There&apos;s no date picker.</p>
            <div className="chips">
              {["in 30m", "3pm", "tomorrow 9am", "fri 2pm"].map((c) => <span className="chip" key={c}>{c}</span>)}
            </div>
            <p className="body" style={{ marginTop: 28 }}><kbd>⌘⏎</kbd> adds the task and opens it, so you can list its steps.</p>
          </div>
          <div className="stage">
            <Shot src="quickadd.png" width={600} height={664} alt="Typing 'Book the car in for its MOT fri 2pm' into quick add. The words 'fri 2pm' turn grey and a chip on the right reads Fri 2pm." />
          </div>
        </div>
      </section>

      <section id="reminders">
        <div className="wrap split flip">
          <div className="copy">
            <p className="label">02 · reminders</p>
            <Heading claim="A nudge when it's due" follow="Tick it off or snooze it" />
            <p className="body">Each reminder arrives as a macOS notification with Done and Snooze 15m on it. Miss one and it waits under Now, its time in red, until you deal with it.</p>
            <p className="body">In the list, press <kbd>s</kbd> and pick 15m, 1h, 3h or tomorrow. Press <kbd>t</kbd> to type any other time.</p>
          </div>
          <div className="stage">
            <Shot src="snooze.png" width={600} height={664} alt="An overdue task, 'Reply to Sam about the invoice', with snooze options below it: 15m, 1h, 3h, Tomorrow and type a time." />
          </div>
        </div>
      </section>

      <section id="agents">
        <div className="wrap split">
          <div className="copy">
            <p className="label">03 · agents</p>
            <Heading claim="Your agents can add to it" follow="Through a local MCP server" />
            <p className="body">Ask Claude Code or Codex to remind you about something and it lands in the same list, tagged with the agent that added it. Agents can break a task into steps, move its time and tick things off.</p>
            <p className="body"><strong>They can&apos;t delete anything.</strong> That stays with you.</p>
            <div className="code"><span className="dim">$</span>{` claude mcp add --scope user nudge -- \\\n    "$PWD/target/Nudge.app/Contents/MacOS/nudge-mcp"`}</div>
            <div className="facts">
              {MCP_TOOLS.map(([tool, does]) => <div className="fact" key={tool}><code>{tool}</code><span>{does}</span></div>)}
            </div>
          </div>
          <div className="stage">
            <Shot src="steps.png" width={600} height={664} alt="A task added by claude-code, 'Check the staging deploy went out', open to show its note and three steps, one ticked." />
          </div>
        </div>
      </section>

      <section id="any-app">
        <div className="wrap">
          <div className="head-row">
            <div>
              <p className="label">04 · from any app</p>
              <Heading claim="Catch it wherever you are" follow="Three shortcuts, any app" />
            </div>
            <p className="body">Nudge doesn&apos;t need to be in front. Change the keys or turn them off in Settings. They need Screen Recording for captures and Accessibility to copy your selection.</p>
          </div>
          <div className="anyapp">
            <div className="card wide">
              <div className="pic"><Shot src="remind.png" width={520} height={180} alt="The remind popup. It quotes the selected sentence, 'Can you send the signed contract over before Thursday's call?', with 'thu 9am' typed in and a Thu 9am chip." /></div>
              <div className="cap"><h3><kbd>⌃⇧R</kbd> Remind me about this</h3><p>Select text anywhere, press it, pick a time. The text becomes a task.</p></div>
            </div>
            <div className="card">
              <div className="pic"><Shot src="note-open.png" width={460} height={509} alt="A note titled Screenshot 21:05 holding a captured terminal with a failing test, and a line of text above it." /></div>
              <div className="cap"><h3><kbd>⌃⇧4</kbd> Capture into a note</h3><p>Draw a box and the capture lands in a new note. <kbd>⌃⇧3</kbd> takes the whole display. Press <kbd>⌘R</kbd> on a note to turn it into a task.</p></div>
            </div>
            <div className="card">
              <div className="pic"><Shot src="settings.png" width={460} height={437} alt="The Settings window: three shortcuts with their keys, and the Screen Recording and Accessibility permissions, both allowed." /></div>
              <div className="cap"><h3>One settings window</h3><p>Three shortcuts and the two permissions they need. That&apos;s every setting.</p></div>
            </div>
          </div>
        </div>
      </section>

      <section id="keys">
        <div className="wrap">
          <div className="head-row">
            <div>
              <p className="label">05 · keys</p>
              <Heading claim="Built for the keyboard" follow="With every key on screen" />
            </div>
            <p className="body">Every action has a key, and the bar at the bottom of the window changes with what you&apos;re doing. Press <kbd>?</kbd> to see all of them.</p>
          </div>
          <div className="keys">
            {KEYS.map(([key, does, detail]) => <div className="key" key={key}><kbd>{key}</kbd><p>{does}<span>{detail}</span></p></div>)}
          </div>
        </div>
      </section>

      <section id="scope">
        <div className="wrap split">
          <div className="copy">
            <p className="label">06 · scope</p>
            <Heading claim="Small on purpose" follow="Here's what it won't do" />
            <p className="body">Nudge holds a short list, lets agents add to it and reminds you at the right time. A new idea has to replace something of similar weight to get in.</p>
          </div>
          <div>
            <ul className="out">{OUT_OF_SCOPE.map((item) => <li key={item}>{item}</li>)}</ul>
            <p className="catch"><strong>One catch.</strong> Reminders only fire while Nudge is running. Closing the window keeps it running, and <kbd>⌘Q</kbd> stops it. Add it to your login items and forget about it.</p>
          </div>
        </div>
      </section>

      <section id="install" className="closing">
        <div className="wrap">
          <Heading className="h1" claim="Put it in nudge" follow="and stop holding it in your head" />
          <p className="body">There&apos;s no signed download yet. It builds from source with one script.</p>
          <div className="code">
            <span className="dim">$</span>{` git clone ${REPO}\n`}
            <span className="dim">$</span>{" cd nudge && ./scripts/bundle.sh\n"}
            <span className="dim">$</span>{" open target/Nudge.app"}
          </div>
          <div className="actions">
            <a className="pill pill-primary" href={REPO}>View on GitHub ›</a>
            <a className="pill pill-link" href={`${REPO}#readme`}>Read the README →</a>
          </div>
        </div>
      </section>

      <footer>
        <div className="wrap foot">
          <Logo size={18} />
          <span>Rust, GPUI and SQLite. Your list is one file on your Mac.</span>
          <nav><a href={REPO}>GitHub</a><a href={`${REPO}#readme`}>README</a></nav>
        </div>
      </footer>
    </>
  );
}

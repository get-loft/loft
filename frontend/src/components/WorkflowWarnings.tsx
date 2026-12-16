import { useId, useState } from "react";
import { ChevronDown, CircleCheck, GitPullRequest, TriangleAlert } from "lucide-react";
import { type WorkflowCheck } from "../lib/api";
import { codeParts } from "../lib/deliveryState";
import { cx } from "../lib/format";
import { AskLead } from "./AskLead";
import { Callout } from "./Callout";

/** Text with `code` spans, as the server words a warning. */
function Ticks({ text }: { text: string }) {
  return <>{text.split("`").map((part, i) => (i % 2 ? <code key={i} className="font-mono text-[11.5px] text-fg">{part}</code> : part))}</>;
}

/** Where each ticket waits for GitHub's CI (GitHub per ticket, or Loft CI and GitHub), the offer to ask the Lead for the
 *  PR that has the heavy jobs skip the draft PR. The user merges that PR: Loft itself changes no workflow. */
function AskForPr({ ask }: { ask: NonNullable<WorkflowCheck["ask_lead"]> }) {
  return (
    <AskLead
      ask={ask}
      className="mt-2"
      icon={<GitPullRequest className="size-3.5" />}
      label={<>Ask {ask.agent_name} for the PR</>}
      note="The heavy jobs can skip the draft and run once, on the ready PR; each ticket still waits for the rest. You merge the PR."
      data="ask-lead-workflows"
    />
  );
}

/** The workflow check of a private repo, on the end-of-planning card: what its workflows spend on the draft spec PR
 *  for nothing, and the Actions minutes each ticket will spend. A warning only: it blocks nothing. With the Delivery's
 *  commits marked (Loft CI, or At the end), a note instead: the draft spends nothing, and the workflows run once on the ready PR. */
export function WorkflowWarnings({ check, className }: { check: WorkflowCheck; className?: string }) {
  if (check.marks) {
    return (
      <Callout tone="accent" icon={<CircleCheck />} className={className}>
        <div data-workflow-warnings data-workflows-marked>
          <Ticks text={check.text} />
        </div>
      </Callout>
    );
  }
  return (
    <Callout tone="warn" icon={<TriangleAlert />} className={className}>
      <div data-workflow-warnings>
        <div className="text-fg">Its workflows spend more Actions minutes than they need to on this private repo.</div>
        <ul className="mt-1 list-disc space-y-1 pl-4">
          {check.warnings.map((w) => (
            <li key={`${w.workflow}:${w.kind}`}>
              <Ticks text={w.text} />
            </li>
          ))}
        </ul>
        <div className="mt-1.5 text-fg-3">{check.text} Each ticket waits for GitHub's CI, so every push runs them. Loft changes no workflow, and the Delivery runs either way.</div>
        {check.ask_lead && <AskForPr ask={check.ask_lead} />}
      </div>
    </Callout>
  );
}

/** A "More" or "Details" link that opens what it controls. */
export function Disclosure({ open, onToggle, controls, children }: { open: boolean; onToggle: () => void; controls: string; children: string }) {
  return (
    <button type="button" aria-expanded={open} aria-controls={controls} onClick={onToggle} className="inline-flex items-center gap-0.5 text-[12.5px] text-fg-3 underline decoration-line-strong underline-offset-[3px] hover:text-fg">
      {children}
      <ChevronDown className={cx("size-3 shrink-0", open && "rotate-180")} />
    </button>
  );
}

/** The same check on the Delivery card: one line at the bottom, with each workflow's finding behind Details. A fix
 *  that is YAML is a code block that scrolls sideways instead of wrapping. With heavy jobs on the draft, Details also
 *  offers to ask the Lead for the PR that has them skip it, unless the commits are marked (Loft CI, or At the end):
 *  then the line says the draft spends no minutes, with why behind Details. */
export function WorkflowLine({ check }: { check: WorkflowCheck }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  if (check.marks) {
    return (
      <div className="grid gap-2 border-t border-line pt-2.5" data-workflow-warnings data-workflows-marked>
        <div className="flex items-center gap-2 text-[12.5px] text-fg-2">
          <CircleCheck className="size-3.5 shrink-0 text-good" />
          <span className="min-w-0 flex-1">No Actions minutes on the draft: GitHub runs once, on the ready PR.</span>
          <Disclosure open={open} onToggle={() => setOpen(!open)} controls={id}>Details</Disclosure>
        </div>
        <p id={id} hidden={!open} className="text-[12.5px] text-fg-2 @min-[440px]:pl-[22px]">
          <Ticks text={check.text} />
        </p>
      </div>
    );
  }
  return (
    <div className="grid gap-2 border-t border-line pt-2.5" data-workflow-warnings>
      <div className="flex items-center gap-2 text-[12.5px] text-fg-2">
        <TriangleAlert className="size-3.5 shrink-0 text-warn" />
        <span className="min-w-0 flex-1">Workflows use extra Actions minutes.</span>
        <Disclosure open={open} onToggle={() => setOpen(!open)} controls={id}>Details</Disclosure>
      </div>
      <div id={id} hidden={!open} className="grid gap-2.5 text-[12.5px] text-fg-2 @min-[440px]:pl-[22px]">
        {check.warnings.map((w) => (
          <div key={`${w.workflow}:${w.kind}`} className="min-w-0">
            <div className="font-mono text-[11.5px] text-fg-3">{w.workflow}</div>
            <div>
              {codeParts(w.text).map((p, i) =>
                p.kind === "block" ? (
                  <pre key={i} tabIndex={0} role="region" aria-label="Workflow fix" className="mt-1 overflow-x-auto rounded-lg border border-line bg-[#050606] px-2.5 py-2 font-mono text-[11.5px] leading-relaxed whitespace-pre text-fg">{p.text}</pre>
                ) : p.kind === "code" ? (
                  <code key={i} className="rounded-[5px] bg-ink-800 px-1 py-px font-mono text-[11.5px] whitespace-nowrap text-fg">{p.text}</code>
                ) : (
                  p.text
                ),
              )}
            </div>
          </div>
        ))}
        <p className="text-fg-3">{check.text} Loft changes no workflow; the Delivery runs either way.</p>
        {check.ask_lead && <AskForPr ask={check.ask_lead} />}
      </div>
    </div>
  );
}

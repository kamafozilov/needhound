# NeedHound product spec

This is the plan, not a list of shipped features. The [sample library](../README.md#open-the-sample-library) and [offline demo](../README.md#try-the-offline-demo) use fixed examples. Linux previews for folders and [public GitHub repositories](../README.md#preview-a-public-github-repository) support optional read-only sharing and a [separately approved result](../README.md#allow-one-result). Live recommendation quality is unverified.

NeedHound helps a developer decide **what is worth building and why**. It runs on their computer and opens a desktop web app on localhost. Opening the app reads the local library. It does not scan projects, contact outside services or require an account with NeedHound.

## Improve one project

Start with the user's existing agent, without copying a prompt or importing conversations.

1. **Choose a folder.** Show the root and proposed scope. Git is optional. If the user cancels before approval, read no project content and save no link.
2. **Read locally.** With permission, read the README and selected manifests, including current edits. Never run project code. Save the link after a successful read. Show a local summary and the files used or skipped. Let the user add a short description if needed. Don't send an empty request.
3. **Review what leaves.** Show the exact, editable content NeedHound would share, its sources, destination and possible usage costs. Omit raw files, local paths and private names by default. Never send secrets, cookies or browser profiles. Only retained evidence can support a claim. Reading is not permission to share.
4. **Ask the agent.** After approval, the user's agent calls NeedHound through the Model Context Protocol (MCP) for this project and returns a result. Offer the same records through a project-bound CLI. A retry with unchanged inputs must not create a second idea.
5. **Review the result.** Show the specific trigger in approved material, a feature, improvement or technology that could help, the closest alternative and the remaining gap. Otherwise explain what evidence is missing. A local observation is not proof of wider demand.

For a **public GitHub repository**, replace the first two steps with a read-only link. Show the target before any network request. Check public metadata without credentials, then confirm the exact revision and file scope before reading content. A checkout and its remote can differ. Keep them separate. Preserve the source commit on recorded results. Never forward repository metadata, raw files or other project data to an agent automatically.

## Discover ideas without a project

The [Linux preview](../README.md#discover-public-reports) collects and reopens leads. A separate [agent review](../README.md#review-a-possible-idea) can return a candidate or explain why the evidence falls short. The user checks independence, the shared need and the alternative before recording a supported idea for [Home](../README.md#open-your-ideas-offline). Live quality evaluation is still planned.

Start with recent Ask HN discussions and public GitHub issues. Show the selected services and any outgoing public query before searching. No repository or sign-in is required. Never derive a query from private context or reuse project credentials.

Require at least two independent reports of the same difficulty, a checked alternative and a specific gap. Copies of one incident count once. Votes alone don't qualify. Keep weak leads in Discover with the reason they fell short. Review the outgoing evidence before sharing it with an agent. Only supported ideas reach Home. Saving one does not create a project.

## What merits a recommendation

- Name the audience, affected workflow, proposed outcome and why it matters now. Link to dated evidence. Separate observations from assumptions. Explain scope and fit with the developer's goals in their chosen language, not implementation steps.
- Check documentation, existing tools and relevant resolutions. State what already works. Suppress solved problems. A search with no match establishes only where and when we looked, not that no solution exists.
- Consider apps, developer tools, libraries and internal tools. Recommend a rewrite only with measurements against the current baseline and a smaller fix on the same workload. Account for migration cost. For new technology, explain the capability gained and its tradeoff.
- Rank by strength of evidence, size of the gap, timeliness and personal fit. Explain the order in words. Feedback can change fit, not evidence.

## One idea, one decision

Home combines active ideas, newest meaningful update first. Each project shows its own ranked recommendations. Library tracks decisions. All views, the CLI and MCP use the same stable idea ID and current decision, even from an old result. Reading, saving and dismissing stored ideas work offline.

| Action | Effect everywhere |
| --- | --- |
| Save | Keep visible and add to Saved. Unsave removes the bookmark. |
| Dismiss or mark implemented | Hide from recommendations and move to the corresponding Library tab. Change no source files or issues. |
| Undo or restore | Undo returns to the prior state. Restore makes an eligible idea active and unsaved. |
| Add evidence | Explain what changed. Repeated evidence changes neither rank nor date. Never reopen a dismissed or implemented idea automatically. |

If an upstream fix closes the gap, stop recommending the idea and label the gap resolved. Keep the history and user decision. An agent may [add a dated note or test result with permission](../README.md#share-one-idea-or-add-a-note). A passing test or patch never closes an idea. Changing the decision requires explicit user approval.

## Runs and recovery

Each run targets one project or one Discover search. Keep the last attempt separate from the last complete analysis. Show sources checked, coverage, changes, failures and the next action. Distinguish no matches, unchanged evidence, insufficient support, no unmet need and an incomplete check.

- Preserve the last complete result on partial failure. Retry failed collection from its checkpoint. A failed alternative check stays pending, not evidence of a gap.
- Stop cancels further work and rejects late results. Report whether delivery occurred or is unknown. A sent request may still cost money. Never resend silently, including after restart.
- Pause on lost access or changed identity. Reconfirm before reading again. Disconnect stops access but retains decisions. Confirm removal separately: stop work and delete that project's local data and grants, not originals, independent ideas or the user's CLI login.

## Scheduling and permissions

The Linux preview supports Manual and Review first for [individual Discover topics](../README.md#schedule-a-public-topic) and [linked folders and public repositories](../README.md#schedule-a-project). On Linux and macOS the background browser session sets up topics, linked folders and public repositories and runs them only while its [runner is on](../README.md#schedule-reviews-in-the-same-window). The runner is off on every launch. On Linux, the separate foreground command still collects: `run-schedules` for Discover or `run-schedules --projects` for projects, including folders. Automatic is not available.

Read, share, schedule and spend are separate permissions. Each project and Discover has its own mode:

| Mode | Behavior |
| --- | --- |
| Manual (default) | Only the user starts a run. |
| Review first | Collect within the approved scope at the chosen interval. Stop at a local draft. No AI request until reviewed and approved. |
| Automatic (gated) | Require explicit approval of scope, account, destination, allowed content changes and interval, provider permission for unattended use and enforceable spending limits. Otherwise offer Review first. |

Schedules require an awake computer and a running app. Skip missed times and targets with a run or draft in progress. Pause on scope, account or provider changes and require new approval. Review new private text separately. Stop at limits. No paid fallback, silent account switch or automatic retry of a model request.

## Measuring quality and speed

Use fixed synthetic or sanitized cases, the same settings and comparable hardware. Include all categories, duplicate reports, solved problems, unsupported rewrites and cases where no idea is correct.

- **Quality:** Check the top five against the original evidence and alternatives. Count supported, distinct, still unsolved suggestions and missed opportunities in the reference set.
- **Speed:** Compare first and unchanged runs. Measure time to first ranked result and total time, separating local work, network waits and model time. Report model calls and cost when known. Unchanged completed inputs should need no new analysis.

See the [implementation order and acceptance checks](architecture.md#implementation-order).

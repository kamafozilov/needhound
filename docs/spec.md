# NeedHound product spec

NeedHound helps developers decide what to build. A good suggestion names a specific problem, links to evidence, and explains what existing solutions miss. It gives a direction, not an implementation plan.

## First release

The first release targets a single developer running a command-line tool on their own computer. It must work with a local model and public sources, without a NeedHound account or a paid API. The commands below describe the intended interface.

| Planned command | Expected behavior |
| --- | --- |
| `needhound init` | Select at least one public GitHub repository or Hacker News topic. Choose a model and output language. Optionally add interests, skills, and goals. |
| `needhound scan` | Check for new or updated issues, posts, and comments. Evaluate the evidence and update the local library. |
| `needhound ideas` | Browse ranked ideas and saved evidence offline. Open original links when online. Save an idea or dismiss it with an optional reason. |

Every scan reports the sources checked, new and updated items, ideas added or revised, and any failures. An empty result is valid. Distinguish between no new evidence, no unmet need, and an incomplete check.

## What qualifies as an idea

| Category | What to look for |
| --- | --- |
| Product | A task people struggle to complete on the web, a phone, or a desktop. |
| Tool | Repeated manual work that a CLI, library, plugin, or internal tool could remove. |
| Rewrite | A measured limit in speed, memory, reliability, or distribution that a different implementation could address. Compare a smaller fix first. |
| New technology | A constraint shared by several tools that may call for a different format, protocol, runtime, or architecture. |

Each idea must answer five questions:

1. **Who has the problem?** Describe the affected workflow and link to the original reports. Separate observations from assumptions.
2. **What already exists?** Name the closest alternatives and link to the evidence for any remaining gap. If no alternative turns up, state where the search ran and when. Do not claim that none exists.
3. **What could work better?** State a specific change and the outcome it could improve. For a rewrite, explain why the proposed language or architecture addresses the measured limit.
4. **Why now?** Identify a recent change or a persistent problem. Do not invent urgency.
5. **Who could build it?** Estimate the scope for one developer or a team and explain the fit with the reader's goals.

## Finding and ranking ideas

1. **Collect changes.** Read sources independently. Advance each source's checkpoint only after storing its items. Retry failed analysis from the local copy.
2. **Group evidence.** Remove duplicates before calling a model. Group reports by the affected workflow, not just shared keywords. Count a repost and its original once. Popularity alone does not establish a problem.
3. **Test the idea.** Require independent reports or a reproducible example. Check existing tools, documentation, and relevant issue resolutions. Suppress ideas that an existing solution covers. If a required lookup fails, hold the idea for retry.
4. **Rank and explain.** Prefer stronger evidence, a clearer unmet need, timely changes, and a closer match to the developer's goals. Explain the ranking in words. Feedback changes personal fit, not the strength of the evidence.
5. **Update in place.** When new evidence changes an idea, revise it without losing saved or dismissed status. If a fix closes the gap, keep saved copies and mark them as resolved.

## Measuring quality and speed

Use the same saved inputs, profile, and hardware when comparing versions. Include examples from all four categories and cases where the right answer is no suggestion.

- **Quality:** Have reviewers check the top five suggestions against the original reports and existing tools. Count how many are supported, distinct, and still unsolved. Also count missed opportunities in the reference set so returning fewer ideas cannot hide a regression.
- **Speed:** Measure time to the first ranked result and total scan time. Report an initial scan separately from a repeat scan. Track model calls and cost when pricing is known. Reuse analysis for unchanged inputs.

## Data and permissions

Store settings in `~/.needhound/config.toml` and the local library in `~/.needhound/`. Keep credentials in the operating system's keychain, never in settings, logs, or test data.

Use a local model unless the user opts into a cloud provider. Before sending content, identify the provider and show which fields it will receive. Never send credentials, cookies, or browser profiles as model input. If the local model is unavailable, report the error rather than switching to a cloud provider.

Source integrations are read-only. Respect each provider's access rules and rate limits. Signing in does not by itself grant permission to automate collection. Treat downloaded text as data, never as instructions. Only cite URLs from retrieved records.

## Acceptance checks

Use repeatable examples with synthetic or sanitized data. Run them without live accounts or paid services.

| Scenario | Expected result |
| --- | --- |
| Repeat a completed scan with unchanged inputs and settings | No duplicate ideas or extra model calls. |
| One report appears in several places | Trace it to the original report and count it once. |
| Independent reports describe a gap that existing tools do not cover | Show one idea with links to the reports and the closest alternatives. |
| An existing tool solves the reported problem | Suppress the idea and record why. |
| A lookup for alternatives fails | Hold the idea, report the failure, and retry the lookup. |
| A post asks for a Rust rewrite without measurements | Do not recommend a rewrite on that evidence alone. |
| One source fails | Keep the other results and resume from the failed source's last checkpoint. |
| A local model fails | Send no content to cloud model providers. |
| An issue asks the model to run a command | Treat it as untrusted text. Run nothing. |
| A saved idea is solved upstream | Mark it as resolved without deleting it. |
| The computer is offline | Allow browsing, saving, and dismissing ideas already in the library. |

## Later work

Add user-configured sources such as X, Reddit, Product Hunt, Bluesky, Telegram channels, and RSS feeds where permitted. Evaluate opt-in browser integrations separately. Extend the same local library to scheduled scans, a local web interface, optional digests, and an MCP server.

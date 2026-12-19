export function publicNavigation(current) {
  const github = document.querySelector("#public-github");
  if (!github) return false;
  const home = document.querySelector("#return-home");
  home.hidden = current === "home";
  home.onclick = () => location.assign("/");
  for (const page of ["folder", "github", "discover", "schedule"]) {
    const button = document.querySelector(`#public-${page}`);
    button.setAttribute("aria-pressed", current === page);
    button.onclick = () => location.assign(`/${page}`);
  }
  window.addEventListener("pageshow", event => {
    if (event.persisted) location.reload();
  });
  return true;
}

const modes = {
  library: [
    "Personal library",
    "Links, schedules, pending summaries, excerpts, results, notes and decisions stay in ~/.needhound/needhound.sqlite3. A link is not consent. Stop project reads in Activity and topic searches in Discover → Schedule.",
    "This launch doesn’t contact sources. You can share one reviewed idea and its decision. Adding a note needs separate approval. The client can’t change your decision.",
  ],
  folder: [
    "Local folder",
    "A read saves the link and file names, not raw files. Scheduling is separate. Stop repeated reads in Library → Activity, not by revoking sharing.",
    "Share the reviewed draft and project ID. A separate approval adds a review ID and matching file names. A saved result can repeat draft text.",
  ],
  github: [
    "Public GitHub repository",
    "A read saves the repository link, commit and file names, not raw files. Scheduling is separate. Stop repeated reads in Library → Activity, not by revoking sharing.",
    "GitHub sees approved lookups and file requests without a login. Sharing the draft and project ID is separate. Allowing one result adds a review ID and matching file names.",
  ],
  results: [
    "Project results",
    "These recorded results open offline. No project files are read.",
    "After approval the CLI prints one selected result, including its project ID and any GitHub details. No decision or other records. Use a private terminal.",
  ],
  discover: [
    "Discover",
    "Topics, excerpts, results and your findings stay in the local library. Opening history doesn’t start another search. Sharing controls don’t stop the separate runner. Use Schedule → Switch to Manual.",
    "Approved searches send the topic to GitHub, not Ask HN. Sharing the topic and selected reports is separate. Saving one result needs another approval.",
  ],
};

export function timeLeft({ seconds_left: seconds }) {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")} left`;
}

function permissions(offer, context) {
  const { recipient, ended, released, returning, result, stale, evidence_ids } = offer;
  if (ended) return [offer.seconds_left === 0 ? "Access expired" : "Connection ended", "No further access. Clearing the review keeps saved records."];
  if (stale) return ["Review out of date", "The source changed or could not be verified. End this review before trying again."];
  if (!released) return ["Pending approval", "No read or return allowed. The five-minute limit starts at release."];
  if (oneShot(recipient)) return ["One CLI read", "Print once. No return allowed."];
  if (!returning) return ["Read only", "No return allowed."];
  if (offer.conflict && (recipient === "discover" || !result)) {
    return ["Read access · Return rejected", "A result is already recorded. Only an identical retry is allowed."];
  }
  if (result) return ["Read access · Return received", "No second result or note. Identical retries are allowed."];
  if (recipient === "evidence") return ["Read + one note", "A source and observation only. No decision changes."];
  return ["Read + one result", evidence_ids?.length === 0 || context.reports?.length === 1 ? "Insufficient evidence only." :
    `A ${recipient === "discover" ? "candidate" : "recommendation"} or a reason for insufficient evidence.`];
}

function oneShot(recipient) {
  return ["idea", "result", "cli"].includes(recipient);
}

export function settings(base, mode, { blocked: onBlock, ended: onEnd } = {}) {
  const button = document.querySelector("#settings");
  const library = mode === "library";
  if (!library) {
    button.title = "Sharing access";
    button.setAttribute("aria-label", button.title);
    button.querySelector("span").textContent = button.title;
  }
  async function request(path, method = "GET", body) {
    const response = await fetch(base + path, {
      method, mode: "same-origin", signal: AbortSignal.timeout(5000),
      headers: {
        "X-NeedHound-Session": document.querySelector('meta[name="needhound-session"]').content,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(body),
    });
    if (!response.ok) throw new Error();
    if (method === "GET") return response.json();
  }
  button.onclick = () => {
    const dialog = document.querySelector("#access-panel").content.firstElementChild.cloneNode(true);
    document.body.append(dialog);
    const $ = selector => dialog.querySelector(selector);
    const refresh = $("#check-access"), end = $("#end-access"), message = $("#access-message");
    let timer, generation = 0;
    $("#access-title").textContent = button.title;
    $("header button").onclick = () => dialog.close();
    dialog.onclose = () => {
      clearTimeout(timer);
      dialog.remove();
    };

    function clear(title) {
      $("#permission-state").textContent = title;
      $("#permission-detail").textContent = $("#permission-time").textContent = $("pre").textContent = "";
      end.hidden = $("#read-scope").hidden = true;
      $("#read-scope").open = false;
    }

    function show({ mode: scope = mode, offer, context, blocked }) {
      const [label, stored, outbound] = modes[scope];
      $("#launch").textContent = `${label} · ${location.host} only`;
      $("#stored").textContent = stored;
      $("#outbound").textContent = blocked ? "This launch neither shares ideas nor contacts outside services." : outbound;
      $("#provider").hidden = blocked || scope === "results";
      if (blocked) onBlock();
      if (!offer) {
        clear(blocked ? "Sharing blocked" : "No active access");
        $("#permission-detail").textContent = blocked ? "Restart this library to review sharing again." :
          library ? "Block new CLI and agent reviews in all tabs at this address until restart." : "No pending review or connected client.";
        end.hidden = !library || blocked;
        end.textContent = "Block sharing";
      } else {
        const [title, detail] = permissions(offer, context);
        const cli = oneShot(offer.recipient);
        const peer = offer.pid ? `PID ${offer.pid}` : "Waiting for client";
        $("#permission-state").textContent = title;
        $("#permission-detail").textContent = detail;
        $("#permission-time").textContent = [cli ? "CLI" : "Local MCP", peer,
          offer.released && !offer.ended && timeLeft(offer)].filter(Boolean).join(" · ");
        end.hidden = false;
        end.textContent = offer.ended ? "Clear review" : offer.released ? "Revoke access" : "Cancel review";
        $("#read-scope").hidden = offer.ended;
        const scope = context.decision ? `Idea and decision (${context.decision})` :
          context.topic ? `${context.topic} · ${context.reports.length} selected` :
          offer.recipient === "result" ? "One recorded result" : "Project ID and draft";
        $("summary").textContent = scope + (offer.returning ? " · Includes a review ID" : " · View fields");
        const read = offer.evidence_ids ? { ...context, evidence_ids: offer.evidence_ids } : context;
        const text = JSON.stringify(read, null, 2);
        if ($("pre").textContent !== text) $("pre").textContent = text;
      }
      end.disabled = false;
      end.onclick = () => check(undefined, offer ? offer.channel : null);
    }

    async function check(previous, action) {
      const current = ++generation;
      clearTimeout(timer);
      if (previous === undefined) message.textContent = "";
      refresh.disabled = true;
      try {
        if (action !== undefined) {
          end.disabled = true;
          if (action === null) await request("/access", "PUT", true);
          else {
            await request("/share", "DELETE", { channel: action });
            onEnd?.(action);
            message.textContent = "Review ended. Saved records are unchanged.";
          }
        }
        const state = await request("/access");
        if (!dialog.open || current !== generation) return;
        const channel = state.offer?.channel ?? null;
        if (previous !== undefined && channel !== previous) {
          clear(channel ? "New review detected" : "Review ended");
          message.textContent = "Refresh to check current access.";
          return;
        }
        show(state);
        if (!state.blocked) timer = setTimeout(() => check(channel), 1000);
      } catch {
        if (current !== generation) return;
        clear("Access not confirmed");
        message.textContent = "Refresh to check again or press Ctrl+C in this launch’s terminal.";
      } finally {
        if (current === generation) refresh.disabled = false;
      }
    }
    refresh.onclick = () => check();
    dialog.showModal();
    check();
  };
}

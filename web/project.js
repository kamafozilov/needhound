const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const session = $('meta[name="needhound-session"]').content;
const descriptions = {
  "README.md": "Word count and common technical terms",
  "Cargo.toml": "Rust package or workspace and dependency count",
  "package.json": "Dependencies and scripts, including test setup",
  "pyproject.toml": "Python tool sections and dependency count",
};

function sidebar(expanded) {
  $("nav").classList.toggle("rail", !expanded);
  $("#toggle").setAttribute("aria-expanded", expanded);
}
sidebar(!compact.matches);
compact.onchange = () => sidebar(!compact.matches);
$("#toggle").onclick = () => sidebar($("nav").classList.contains("rail"));

async function request(method, body, path = "project") {
  const response = await fetch(`/api/${path}`, {
    method, body, mode: "same-origin",
    headers: { "X-NeedHound-Session": session, "Content-Type": "application/json" },
  });
  if (!response.ok) throw new Error(String(response.status));
  if (method !== "DELETE") return response.json();
}

function finish(message) {
  $("#workspace").hidden = true;
  $("aside").hidden = true;
  $("#status").textContent = message;
  $("#status").hidden = false;
}

function selected() {
  return Array.from(document.querySelectorAll("#choices input:checked"), input => input.value);
}

function update() {
  const files = selected();
  $("#selected").textContent = `${files.length} ${files.length === 1 ? "file" : "files"} selected`;
  $("#selection").textContent = files.join(", ") || "Select a file to continue.";
  $("#approve").disabled = !files.length;
}

function showReview({ root, sources, rules }) {
  $("#root").textContent = root;
  for (const { name, unavailable } of sources) {
    const row = $("#choice").content.firstElementChild.cloneNode(true);
    row.querySelector("b").textContent = name;
    row.querySelector("small").textContent = unavailable ?
      "Unavailable, unsafe or over 64 KiB" : descriptions[name];
    const box = row.querySelector("input");
    box.value = name;
    box.disabled = unavailable;
    box.checked = !unavailable && name === "README.md";
    box.onchange = update;
    $("#choices").append(row);
  }
  $("#missing").hidden = sources.some(s => !s.unavailable);
  if (rules.length) {
    $("#rules").hidden = false;
    $("#rule-names").textContent = rules.map(r => r.name).join(", ");
    $("#policy").textContent = `Also read: ${rules.map(r => r.name).join(", ")}`;
  }
  update();
  $("#status").hidden = true;
  $("#workspace").hidden = false;
  $("aside").hidden = false;
}

function showPreview({ project_id, snapshot }) {
  $("#review").hidden = true;
  $("#summary").hidden = false;
  $("#outcome").textContent = project_id ?
    "Linked on this computer. The draft uses only these observations." :
    "No usable files. Nothing linked. Check the skipped files and restart with your project folder.";
  for (const [id, lines] of [["#facts", snapshot.facts], ["#skipped", snapshot.skipped]]) {
    $(id).hidden = !lines.length;
    for (const line of lines) {
      if (id === "#facts") {
        const title = document.createElement("h4");
        title.textContent = line.split(":")[0];
        $(id).append(title);
      }
      const p = document.createElement("p");
      p.textContent = id === "#facts" ? line.slice(line.indexOf(":") + 2) : line;
      $(id).append(p);
    }
  }
  $("aside").hidden = !project_id;
  if (!project_id) return;
  $("#sharing").hidden = false;
  $("#scope").hidden = true;
  $("#approve").hidden = $("#cancel").hidden = true;
  $("#preview").hidden = false;
  $("#sources").textContent = `Based on ${snapshot.used.join(", ")}.`;
  $("#draft").value = snapshot.draft;
  $("#reset").onclick = () => { $("#draft").value = snapshot.draft; };
  $("#project-id").textContent = `Project ID: ${project_id}`;
  $("#codex").onclick = () => review(project_id, "codex");
  $("#cli").onclick = () => review(project_id, "cli");
  edit();
}

function edit() {
  $("#step").textContent = "Outgoing preview";
  $("#boundary").textContent = "Local only";
  $("#privacy").textContent = "No recipient, no charge. Edits stay on this page until you choose a review.";
  $("#draft").readOnly = false;
  $("#summary").hidden = $("#edit-help").hidden = $("#reset").hidden = false;
  $("#pair").hidden = $("footer").hidden = $("#project-id").hidden = true;
  $("#cli").disabled = $("#codex").disabled = false;
}

function share(method, data) {
  return request(method, JSON.stringify(data), "share");
}

async function stop(channel) {
  $("#back").disabled = $("#release").disabled = true;
  try {
    await share("DELETE", { channel });
    edit();
  } catch {
    finish("Could not confirm revocation. Stop NeedHound in the terminal with Ctrl+C.");
  }
}

async function review(project_id, recipient) {
  const context = { project_id, draft: $("#draft").value };
  const codex = recipient === "codex";
  $("#draft").readOnly = $("#cli").disabled = $("#codex").disabled = $("#reset").disabled = true;
  $("#invalid").hidden = true;
  let offer;
  try {
    offer = await share("POST", { recipient, context });
  } catch (error) {
    edit();
    $("#invalid").hidden = false;
    $("#invalid").textContent = error.message === "422" || error.message === "413" ?
      "Use nonempty plain text up to 4 KiB. Remove slashes and control characters." :
      "Could not prepare a review. Reload to check for an existing connection.";
    return;
  } finally {
    $("#reset").disabled = false;
  }
  $("#draft").value = context.draft;
  $("#step").textContent = "Review release";
  $("#summary").hidden = $("#edit-help").hidden = $("#reset").hidden = true;
  $("#pair").hidden = $("footer").hidden = $("#project-id").hidden = false;
  $("#recipient").textContent = codex ? "Codex · Local MCP" : "NeedHound CLI";
  $("#instructions").textContent = codex ?
    "With needhound on your PATH, start a trusted Codex session in a separate, empty folder." :
    "Run this in a private terminal with needhound on your PATH. Keep the command open.";
  $("#command").textContent = codex ?
    `codex -c 'mcp_servers.needhound={command="needhound",args=["mcp","${offer.channel}"]}'` :
    `needhound context ${offer.channel}`;
  $("#verify").textContent = codex ?
    "Check that the bridge PID below belongs to the needhound process started by your Codex process (PPID). We check your local user and bridge PID, not the app or account." :
    "Match the PID below with the one printed in your terminal. We check your local user and process ID, not the app.";
  $("#processes").hidden = !codex;
  $("#permission").textContent = codex ?
    "Only this connection can call read_context for 5 minutes. It gets the project ID and exact text on the right." :
    "Print the project ID and exact text on the right once as JSON, immediately after release.";
  $("#boundary").textContent = codex ? "Provider usage" : "Terminal output";
  $("#privacy").textContent = codex ?
    "Codex may send this to its provider. Plan limits and charges are unknown. NeedHound makes no model call." :
    "No model call or provider charge. Anyone who can see or record the output can read this draft.";
  $("#draft").scrollTop = 0;
  $("article").scrollTop = $("main").scrollTop = 0;
  $("#back").disabled = $("#back").hidden = false;
  $("#back").textContent = "Back to edit";
  $("#release").hidden = false;
  $("#release").disabled = true;
  $("#release").textContent = codex ? "Release to Codex" : "Release to CLI";
  watch(offer, context);
}

function watch(offer, context) {
  let timer;
  let generation = 0;
  $("#back").onclick = () => {
    generation++;
    clearTimeout(timer);
    stop(offer.channel);
  };
  function update({ channel, pid, released, ended }) {
    $("#release").disabled = !pid || released || ended;
    $("#release").hidden = released || ended;
    $("#back").textContent = released && !ended ? "Revoke access" : "Back to edit";
    $("#connection").textContent = ended ? "Connection ended. No further reads." :
      released ? `Released to PID ${pid}.` : pid ? `Connected · PID ${pid}` : "Waiting for a connection...";
    if (ended) return;
    $("#release").onclick = async () => {
      generation++;
      clearTimeout(timer);
      $("#release").disabled = $("#back").disabled = true;
      try {
        if ($("#draft").value !== context.draft) throw new Error();
        update(await share("PUT", { channel, pid, recipient: offer.recipient, context }));
      } catch {
        uncertain();
      } finally {
        $("#back").disabled = false;
      }
    };
    timer = setTimeout(async () => {
      const current = generation;
      try {
        const next = await share("GET");
        if (next.channel !== channel) throw new Error();
        if (current === generation) update(next);
      } catch {
        if (current === generation) uncertain();
      }
    }, 1000);
  }
  function uncertain() {
    $("#connection").textContent = "Access unknown. Revoke or stop the service with Ctrl+C.";
    $("#release").hidden = true;
    $("#back").textContent = "Revoke access";
  }
  update(offer);
}

async function decide(approve) {
  const files = selected();
  for (const el of document.querySelectorAll("input, footer button")) el.disabled = true;
  try {
    if (approve) showPreview(await request("POST", JSON.stringify({ files })));
    else {
      await request("DELETE");
      finish("Canceled. No file contents read or link saved. Restart the command to review again.");
    }
  } catch (error) {
    finish(error.message === "409" ?
      "The folder changed or could not be read safely. No link saved. Restart the command to review the files again." :
      "This review ended or could not be confirmed. Restart the command to review again.");
  }
}

$("#approve").onclick = () => decide(true);
$("#cancel").onclick = () => decide(false);
try {
  showReview(await request("GET"));
} catch {
  finish("This review is no longer available. Restart the command to review again.");
  try {
    const status = await share("GET");
    if (!status.ended) {
      $("#status").textContent = "A sharing session is still open. ";
      const revoke = document.createElement("button");
      revoke.textContent = "Revoke access";
      revoke.onclick = async () => {
        try {
          await share("DELETE", { channel: status.channel });
          finish("Access revoked. Restart the command to review again.");
        } catch {
          finish("Stop NeedHound in the terminal with Ctrl+C to end access.");
        }
      };
      $("#status").append(revoke);
    }
  } catch {
    finish("Review unavailable. Stop NeedHound with Ctrl+C to end any access.");
  }
}

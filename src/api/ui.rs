use axum::response::Html;

pub async fn admin_ui() -> Html<&'static str> {
    Html(ADMIN_UI)
}

const ADMIN_UI: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Garden Relay</title>
  <style>
    :root {
      color-scheme: light;
      --bg: #f7f7f4;
      --ink: #202421;
      --muted: #626a65;
      --line: #d8ddd7;
      --panel: #ffffff;
      --accent: #1c7c74;
      --accent-strong: #105d57;
      --warn: #a86505;
      --danger: #a33b31;
      --ok: #287143;
    }

    * { box-sizing: border-box; }

    body {
      margin: 0;
      background: var(--bg);
      color: var(--ink);
      font: 14px/1.4 ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    }

    header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 16px;
      padding: 18px 24px;
      border-bottom: 1px solid var(--line);
      background: var(--panel);
      position: sticky;
      top: 0;
      z-index: 2;
    }

    h1 {
      margin: 0;
      font-size: 18px;
      font-weight: 700;
    }

    main {
      display: grid;
      grid-template-columns: 280px minmax(0, 1fr);
      min-height: calc(100vh - 62px);
    }

    nav {
      border-right: 1px solid var(--line);
      padding: 18px;
      background: #fbfbf8;
    }

    nav button, .action {
      border: 1px solid var(--line);
      background: var(--panel);
      color: var(--ink);
      border-radius: 6px;
      min-height: 34px;
      padding: 7px 10px;
      font: inherit;
      cursor: pointer;
    }

    nav button {
      display: flex;
      width: 100%;
      align-items: center;
      justify-content: space-between;
      margin-bottom: 8px;
      text-align: left;
    }

    nav button.active {
      border-color: var(--accent);
      color: var(--accent-strong);
      font-weight: 650;
    }

    .content {
      padding: 22px 24px 42px;
      min-width: 0;
    }

    .toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      margin-bottom: 14px;
    }

    h2 {
      margin: 0;
      font-size: 16px;
    }

    .grid {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 18px;
    }

    table {
      width: 100%;
      border-collapse: collapse;
      background: var(--panel);
      border: 1px solid var(--line);
    }

    th, td {
      border-bottom: 1px solid var(--line);
      padding: 10px 12px;
      text-align: left;
      vertical-align: top;
    }

    th {
      color: var(--muted);
      font-size: 12px;
      font-weight: 650;
      text-transform: uppercase;
    }

    tr:last-child td { border-bottom: 0; }

    tr.selected-row td {
      background: var(--ink);
      color: #fff;
      border-bottom-color: var(--ink);
    }

    tr.selected-row .action {
      background: #fff;
      border-color: #fff;
      color: var(--ink);
      font-weight: 700;
    }

    tr.selected-row .status {
      background: transparent;
      border-color: rgba(255, 255, 255, 0.55);
      color: #fff;
    }

    code, pre, textarea {
      font: 12px/1.45 ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    }

    pre {
      overflow: auto;
      max-height: 340px;
      margin: 0;
      padding: 12px;
      border: 1px solid var(--line);
      background: #111513;
      color: #ecf1ed;
      border-radius: 6px;
    }

    textarea {
      width: 100%;
      min-height: 220px;
      resize: vertical;
      border: 1px solid var(--line);
      border-radius: 6px;
      padding: 12px;
      background: var(--panel);
      color: var(--ink);
    }

    input, select {
      width: 100%;
      min-height: 34px;
      border: 1px solid var(--line);
      border-radius: 6px;
      padding: 6px 8px;
      background: var(--panel);
      color: var(--ink);
      font: inherit;
    }

    label {
      display: grid;
      gap: 5px;
      color: var(--muted);
      font-size: 12px;
      font-weight: 650;
    }

    label span {
      color: var(--muted);
    }

    .split {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(320px, 0.7fr);
      gap: 18px;
      align-items: start;
    }

    .policy-layout {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 18px;
      align-items: start;
    }

    .policy-editor-layout {
      display: grid;
      grid-template-columns: minmax(320px, 1fr) minmax(320px, 1fr);
      gap: 18px;
      align-items: start;
    }

    .builder {
      display: grid;
      gap: 14px;
      padding: 14px;
      border: 1px solid var(--line);
      background: var(--panel);
    }

    .builder-section {
      display: grid;
      gap: 10px;
    }

    .builder-section-title {
      color: var(--ink);
      font-size: 12px;
      font-weight: 750;
      text-transform: uppercase;
    }

    .field-grid {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 10px;
    }

    .field-grid .wide {
      grid-column: 1 / -1;
    }

    .editor-stack {
      display: grid;
      gap: 10px;
    }

    .playground-layout {
      display: grid;
      grid-template-columns: minmax(320px, 1fr) minmax(320px, 1fr);
      gap: 18px;
      align-items: start;
    }

    .playground-column {
      display: grid;
      gap: 14px;
    }

    .playground-column textarea { min-height: 150px; }
    #playground-request { min-height: 240px; }
    #playground-result { min-height: 180px; }

    .result-summary {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      min-height: 42px;
      padding: 8px 12px;
      border: 1px solid var(--line);
      background: var(--panel);
    }

    .result-summary.matched { border-left: 4px solid var(--warn); }
    .result-summary.not-matched { border-left: 4px solid var(--ok); }
    .result-summary.error { border-left: 4px solid var(--danger); }

    .status {
      display: inline-flex;
      align-items: center;
      min-height: 24px;
      padding: 2px 8px;
      border-radius: 999px;
      font-size: 12px;
      border: 1px solid var(--line);
      background: #f4f6f3;
    }

    .status.pending { color: var(--warn); }
    .status.approved { color: var(--ok); }
    .status.denied, .status.failed { color: var(--danger); }
    .status.completed { color: var(--ok); }
    .status.consumed { color: var(--muted); }

    .row-actions {
      display: flex;
      gap: 8px;
      flex-wrap: wrap;
    }

    .primary {
      background: var(--accent);
      border-color: var(--accent);
      color: #fff;
    }

    .danger {
      border-color: #e0b7b2;
      color: var(--danger);
    }

    .muted { color: var(--muted); }
    .hidden { display: none !important; }

    .login-screen {
      min-height: 100vh;
      display: grid;
      place-items: center;
      padding: 24px;
    }

    .login-panel {
      width: min(420px, 100%);
      display: grid;
      gap: 16px;
      padding: 20px;
      border: 1px solid var(--line);
      background: var(--panel);
    }

    .management-grid {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 18px;
    }

    .management-section { display: grid; gap: 10px; align-content: start; }
    .management-section.wide { grid-column: 1 / -1; }

    @media (max-width: 860px) {
      main { grid-template-columns: 1fr; }
      nav {
        display: flex;
        gap: 8px;
        overflow-x: auto;
        border-right: 0;
        border-bottom: 1px solid var(--line);
      }
      nav button { min-width: 160px; margin-bottom: 0; }
      .split { grid-template-columns: 1fr; }
      .policy-layout { grid-template-columns: 1fr; }
      .policy-editor-layout { grid-template-columns: 1fr; }
      .playground-layout { grid-template-columns: 1fr; }
      .management-grid { grid-template-columns: 1fr; }
      .management-section.wide { grid-column: auto; }
      header { align-items: flex-start; flex-direction: column; }
    }
  </style>
</head>
<body>
  <section class="login-screen hidden" id="login-screen">
    <form class="login-panel" id="login-form">
      <h1>Garden Relay</h1>
      <label><span>Bootstrap token</span><input id="login-token" type="password" autocomplete="current-password"></label>
      <button class="action primary" type="submit">Sign in</button>
      <span class="status failed hidden" id="login-error"></span>
    </form>
  </section>
  <div id="admin-shell" class="hidden">
  <header>
    <h1>Garden Relay</h1>
    <div class="row-actions">
      <span class="muted" id="operator-name"></span>
      <button class="action" id="refresh">Refresh</button>
      <button class="action" id="logout">Sign out</button>
    </div>
  </header>
  <main>
    <nav>
      <button data-view="requests" class="active">Requests <span id="request-count">0</span></button>
      <button data-view="policies">Policies <span id="policy-count">0</span></button>
      <button data-view="playground">Playground</button>
      <button data-view="tenants">Tenants <span id="tenant-count">0</span></button>
    </nav>
    <section class="content">
      <section id="requests-view">
        <div class="toolbar">
          <h2>Recent Requests</h2>
          <div class="row-actions">
            <select id="request-tenant"><option value="">All tenants</option></select>
            <span class="muted" id="requests-updated"></span>
          </div>
        </div>
        <div class="split">
          <div id="requests-table"></div>
          <pre id="request-detail">{}</pre>
        </div>
      </section>

      <section id="policies-view" class="hidden">
        <div class="toolbar">
          <h2>Policies</h2>
          <div class="row-actions">
            <button class="action" id="builder-from-json">Load JSON</button>
            <button class="action" id="builder-to-json">Build JSON</button>
            <button class="action primary" id="save-policy">Save Policy</button>
          </div>
        </div>
        <div class="policy-layout">
          <div id="policies-table"></div>
          <div class="field-grid">
            <label><span>Scope</span><select id="policy-scope"><option value="global">Global</option><option value="tenant">Tenant</option><option value="app">App</option></select></label>
            <label><span>Tenant</span><select id="policy-tenant"></select></label>
            <label><span>App</span><select id="policy-app"></select></label>
          </div>
          <div class="policy-editor-layout">
            <div class="builder" id="policy-builder">
              <div class="builder-section">
                <div class="builder-section-title">Policy</div>
                <div class="field-grid">
                  <label class="wide"><span>Name</span><input id="builder-name" type="text"></label>
                  <label><span>Phase</span><select id="builder-phase"></select></label>
                </div>
              </div>
              <div class="builder-section">
                <div class="builder-section-title">Condition</div>
                <div class="field-grid">
                  <label class="wide"><span>Field</span><select id="builder-condition"></select></label>
                  <div class="wide field-grid" id="builder-condition-fields"></div>
                </div>
              </div>
              <div class="builder-section">
                <div class="builder-section-title">Effects</div>
                <div id="builder-effects-table"></div>
                <div class="row-actions">
                  <button class="action" id="builder-add-effect">Add Effect</button>
                  <button class="action danger" id="builder-remove-effect">Remove Effect</button>
                </div>
                <div class="field-grid">
                  <label class="wide"><span>Selected effect</span><select id="builder-effect"></select></label>
                </div>
                <div class="field-grid" id="builder-effect-fields"></div>
              </div>
            </div>
            <div class="editor-stack">
              <textarea id="policy-editor" spellcheck="false"></textarea>
            </div>
          </div>
        </div>
      </section>

      <section id="playground-view" class="hidden">
        <div class="toolbar">
          <h2>Policy Playground</h2>
          <div class="row-actions">
            <button class="action" id="playground-use-draft">Use Policy Draft</button>
            <button class="action primary" id="playground-run">Run Evaluation</button>
          </div>
        </div>
        <div class="playground-layout">
          <div class="playground-column">
            <div class="field-grid">
              <label><span>Tenant scope</span><select id="playground-tenant"><option value="">No tenant</option></select></label>
              <label><span>App scope</span><select id="playground-app"><option value="">No app</option></select></label>
            </div>
            <label><span>Draft policy</span><textarea id="playground-policy" spellcheck="false"></textarea></label>
            <label><span>Sample headers</span><textarea id="playground-headers" spellcheck="false"></textarea></label>
          </div>
          <div class="playground-column">
            <label><span>Chat completion request</span><textarea id="playground-request" spellcheck="false"></textarea></label>
            <label><span>Sample classification (route rules)</span><textarea id="playground-classification" spellcheck="false" placeholder='{"intent":"debugging","complexity":"high"}'></textarea></label>
            <label><span>Optional provider response</span><textarea id="playground-response" spellcheck="false"></textarea></label>
            <div class="result-summary" id="playground-summary">
              <strong id="playground-status">Not run</strong>
              <span class="muted" id="playground-phase"></span>
            </div>
            <pre id="playground-result">{}</pre>
          </div>
        </div>
      </section>

      <section id="tenants-view" class="hidden">
        <div class="toolbar">
          <h2>Tenants and Access</h2>
          <div class="row-actions">
            <input id="new-tenant-name" type="text" placeholder="Tenant name">
            <button class="action primary" id="create-tenant">Add Tenant</button>
          </div>
        </div>
        <div class="management-grid">
          <div class="management-section wide">
            <label><span>Selected tenant</span><select id="tenant-select"></select></label>
          </div>
          <div class="management-section">
            <div class="toolbar"><h2>Apps</h2></div>
            <div id="apps-table"></div>
            <div class="row-actions"><input id="new-app-name" type="text" placeholder="App name"><button class="action" id="create-app">Add App</button></div>
          </div>
          <div class="management-section">
            <div class="toolbar"><h2>Users</h2></div>
            <div id="users-table"></div>
            <div class="field-grid">
              <input id="new-user-external-id" type="text" placeholder="External ID">
              <input id="new-user-display-name" type="text" placeholder="Display name">
            </div>
            <button class="action" id="create-user">Add User</button>
          </div>
          <div class="management-section wide">
            <div class="toolbar"><h2>App Keys</h2></div>
            <label><span>Selected app</span><select id="app-select"></select></label>
            <div id="keys-table"></div>
            <div class="row-actions"><input id="new-key-name" type="text" placeholder="Key name"><button class="action" id="create-key">Create Key</button></div>
            <pre id="created-key" class="hidden"></pre>
          </div>
          <div class="management-section wide">
            <div class="toolbar"><h2>Operators</h2></div>
            <div id="operators-table"></div>
            <div class="row-actions"><input id="new-operator-name" type="text" placeholder="Operator name"><button class="action" id="create-operator">Add Operator</button></div>
            <pre id="created-operator-key" class="hidden"></pre>
          </div>
        </div>
      </section>
    </section>
  </main>
  </div>

  <script>
    const state = {
      requests: [],
      policies: [],
      scopedPolicies: [],
      activeView: "requests",
      selectedRequestId: null,
      requestTenantId: null,
      builderEffects: [],
      selectedEffectIndex: 0,
      selectedPolicyId: null,
      session: null,
      tenants: [],
      apps: [],
      users: [],
      keys: [],
      operators: [],
      selectedTenantId: null,
      selectedAppId: null,
    };

    const policyTemplate = {
      name: "require_tenant",
      phase: "before_model",
      if: { missing_header: "x-garden-tenant" },
      then: { effect: "deny", reason: "Tenant header is required." }
    };

    const playgroundRequestTemplate = {
      model: "gpt-4.1-mini",
      messages: [{ role: "user", content: "Say hello from behind Garden Relay." }]
    };

    const phaseOptions = [
      ["before_input", "before_input"],
      ["before_model", "before_model"],
      ["after_model", "after_model"],
      ["before_response", "before_response"],
    ];

    const conditionOptions = [
      ["always", "always"],
      ["missing_header", "missing_header"],
      ["header_equals", "header_equals"],
      ["model", "model"],
      ["tenant_id", "tenant_id"],
      ["app_id", "app_id"],
      ["user_id", "user_id"],
      ["input_contains", "input_contains"],
      ["request_json_equals", "request_json_equals"],
      ["response_contains", "response_contains"],
      ["response_json_equals", "response_json_equals"],
      ["estimated_input_tokens_greater_than", "estimated_input_tokens_greater_than"],
      ["tool_name", "tool_name"],
    ];

    const effectOptions = [
      ["deny", "deny"],
      ["log", "log"],
      ["disable_tools", "disable_tools"],
      ["augment", "augment"],
    ];

    const $ = (id) => document.getElementById(id);
    const pretty = (value) => JSON.stringify(value, null, 2);

    async function fetchJson(path, options) {
      const response = await fetch(path, options);
      if (!response.ok) {
        const text = await response.text();
        throw new Error(text || response.statusText);
      }
      return response.json();
    }

    async function refresh() {
      const [requests, scopedPolicies, tenants, operators] = await Promise.all([
        fetchJson(state.requestTenantId ? `/v1/requests?tenant_id=${encodeURIComponent(state.requestTenantId)}` : "/v1/requests"),
        fetchJson("/v1/scoped-policies"),
        fetchJson("/v1/tenants"),
        fetchJson("/v1/operators"),
      ]);
      state.requests = requests;
      state.scopedPolicies = scopedPolicies;
      state.policies = scopedPolicies.map((record) => record.policy);
      state.tenants = tenants;
      state.operators = operators;
      if (!state.requests.some((request) => request.request_id === state.selectedRequestId)) {
        state.selectedRequestId = state.requests[0]?.request_id || null;
      }
      if (!state.tenants.some((tenant) => tenant.id === state.selectedTenantId)) {
        state.selectedTenantId = state.tenants[0]?.id || null;
      }
      await loadTenantResources();
      render();
    }

    function render() {
      $("request-count").textContent = state.requests.length;
      $("policy-count").textContent = state.policies.length;
      $("tenant-count").textContent = state.tenants.length;
      renderRequests();
      renderPolicies();
      renderTenants();
    }

    async function loadTenantResources() {
      if (!state.selectedTenantId) {
        state.apps = [];
        state.users = [];
        state.keys = [];
        state.selectedAppId = null;
        return;
      }
      [state.apps, state.users] = await Promise.all([
        fetchJson(`/v1/tenants/${encodeURIComponent(state.selectedTenantId)}/apps`),
        fetchJson(`/v1/tenants/${encodeURIComponent(state.selectedTenantId)}/users`),
      ]);
      if (!state.apps.some((app) => app.id === state.selectedAppId)) {
        state.selectedAppId = state.apps[0]?.id || null;
      }
      state.keys = state.selectedAppId
        ? await fetchJson(`/v1/apps/${encodeURIComponent(state.selectedAppId)}/keys`)
        : [];
    }

    function renderTenants() {
      $("tenant-select").innerHTML = state.tenants.map((tenant) => `<option value="${escapeHtml(tenant.id)}">${escapeHtml(tenant.name)}</option>`).join("");
      $("tenant-select").value = state.selectedTenantId || "";
      $("app-select").innerHTML = state.apps.map((app) => `<option value="${escapeHtml(app.id)}">${escapeHtml(app.name)}</option>`).join("");
      $("app-select").value = state.selectedAppId || "";
      $("apps-table").innerHTML = table(["Name", "Status"], state.apps.map((app) => [escapeHtml(app.name), app.active ? "Active" : "Inactive"]));
      $("users-table").innerHTML = table(["External ID", "Name"], state.users.map((user) => [escapeHtml(user.external_id), escapeHtml(user.display_name || "")]));
      $("keys-table").innerHTML = table(["Name", "Prefix", "Status", ""], state.keys.map((key) => [
        escapeHtml(key.name),
        `<code>${escapeHtml(key.prefix)}</code>`,
        key.revoked_at ? "Revoked" : "Active",
        key.revoked_at ? "" : `<button class="action danger" data-revoke-key="${escapeHtml(key.id)}">Revoke</button>`,
      ]));
      $("operators-table").innerHTML = table(["Name", "Status", ""], state.operators.map((operator) => [
        escapeHtml(operator.name),
        operator.active ? "Active" : "Inactive",
        operator.active && operator.id !== state.session?.operator?.id ? `<button class="action danger" data-deactivate-operator="${escapeHtml(operator.id)}">Deactivate</button>` : "",
      ]));
    }

    function initializePlayground() {
      $("playground-policy").value ||= pretty(state.policies[0] || policyTemplate);
      $("playground-headers").value ||= pretty({});
      $("playground-request").value ||= pretty(playgroundRequestTemplate);
      $("playground-tenant").innerHTML = `<option value="">No tenant</option>${state.tenants.map((tenant) => `<option value="${escapeHtml(tenant.id)}">${escapeHtml(tenant.name)}</option>`).join("")}`;
      const apps = state.apps.filter((app) => app.tenant_id === $("playground-tenant").value);
      $("playground-app").innerHTML = `<option value="">No app</option>${apps.map((app) => `<option value="${escapeHtml(app.id)}">${escapeHtml(app.name)}</option>`).join("")}`;
    }

    async function runPlayground() {
      const runButton = $("playground-run");
      runButton.disabled = true;
      runButton.textContent = "Running...";
      setPlaygroundSummary("Running", "", "");
      try {
        const responseText = $("playground-response").value.trim();
        const classificationText = $("playground-classification").value.trim();
        const result = await fetchJson("/v1/playground/evaluate", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            policy: parseRequiredJson("Draft policy", $("playground-policy").value),
            headers: parseRequiredJson("Sample headers", $("playground-headers").value),
            request: parseRequiredJson("Chat completion request", $("playground-request").value),
            response: responseText ? parseRequiredJson("Provider response", responseText) : null,
            classification: classificationText ? parseRequiredJson("Sample classification", classificationText) : null,
            tenant_id: $("playground-tenant").value || null,
            app_id: $("playground-app").value || null,
          }),
        });
        $("playground-result").textContent = pretty(Object.hasOwn(result, "route") ? result : result.decision);
        setPlaygroundSummary(
          result.matched ? "Matched" : "Not matched",
          result.decision.phase,
          result.matched ? "matched" : "not-matched"
        );
      } catch (error) {
        $("playground-result").textContent = formatApiError(error.message);
        setPlaygroundSummary("Evaluation failed", "", "error");
      } finally {
        runButton.disabled = false;
        runButton.textContent = "Run Evaluation";
      }
    }

    function setPlaygroundSummary(status, phase, className) {
      $("playground-status").textContent = status;
      $("playground-phase").textContent = phase;
      $("playground-summary").className = `result-summary ${className}`.trim();
    }

    function parseRequiredJson(label, value) {
      try {
        return JSON.parse(value);
      } catch (error) {
        throw new Error(`${label}: ${error.message}`);
      }
    }

    function formatApiError(message) {
      try {
        const value = JSON.parse(message);
        return value.message || pretty(value);
      } catch {
        return message;
      }
    }

    function renderRequests() {
      $("request-tenant").innerHTML = `<option value="">All tenants</option>${state.tenants.map((tenant) => `<option value="${escapeHtml(tenant.id)}">${escapeHtml(tenant.name)}</option>`).join("")}`;
      $("request-tenant").value = state.requestTenantId || "";
      $("requests-updated").textContent = new Date().toLocaleTimeString();
      if (!state.requests.length) {
        $("requests-table").innerHTML = table(["Request", "Model", "Tenant", "Status"], []);
        $("request-detail").textContent = "{}";
        return;
      }

      $("requests-table").innerHTML = table(["Request", "Model", "Tenant", "Status"], state.requests.map((request) => {
        const relay = request.relay_request || {};
        const meta = relay.metadata || {};
        const status = request.outcome ? request.outcome.status : "running";
        return {
          rowClass: request.request_id === state.selectedRequestId ? "selected-row" : "",
          cells: [
            `<button class="action" data-request="${request.request_id}">${shortId(request.request_id)}</button>`,
            escapeHtml(relay.model || ""),
            escapeHtml(meta.tenant_id || ""),
            `<span class="status ${escapeHtml(status)}">${escapeHtml(status)}</span>`
          ],
        };
      }));
      const selectedRequest = state.requests.find((request) => request.request_id === state.selectedRequestId) || state.requests[0];
      $("request-detail").textContent = pretty(selectedRequest);
    }

    function renderPolicies() {
      $("policy-editor").value ||= pretty(state.policies[0] || policyTemplate);
      fillBuilderFromPolicy(parsePolicyEditor() || state.policies[0] || policyTemplate);
      $("policies-table").innerHTML = table(["Name", "Scope", "Phase", "Effect"], state.scopedPolicies.map((record) => [
        `<button class="action" data-policy-id="${escapeHtml(record.policy_id)}">${escapeHtml(record.policy.name)}</button>`,
        escapeHtml(record.app_id || record.tenant_id || "Global"),
        escapeHtml(record.policy.phase),
        escapeHtml(effectSummary(record.policy.then)),
      ]));
      renderPolicyScopeOptions();
    }

    function renderPolicyScopeOptions() {
      const tenantId = $("policy-tenant").value;
      const appId = $("policy-app").value;
      $("policy-tenant").innerHTML = state.tenants.map((tenant) => `<option value="${escapeHtml(tenant.id)}">${escapeHtml(tenant.name)}</option>`).join("");
      $("policy-tenant").value = tenantId || state.selectedTenantId || state.tenants[0]?.id || "";
      const apps = state.apps.filter((app) => app.tenant_id === $("policy-tenant").value);
      $("policy-app").innerHTML = apps.map((app) => `<option value="${escapeHtml(app.id)}">${escapeHtml(app.name)}</option>`).join("");
      $("policy-app").value = appId || apps[0]?.id || "";
    }

    function renderBuilderOptions() {
      $("builder-phase").innerHTML = optionsHtml(phaseOptions);
      $("builder-condition").innerHTML = optionsHtml(conditionOptions);
      $("builder-effect").innerHTML = optionsHtml(effectOptions);
      renderConditionFields();
      state.builderEffects = [clone(policyTemplate.then)];
      state.selectedEffectIndex = 0;
      fillSelectedEffectFields();
    }

    function renderConditionFields() {
      const type = $("builder-condition").value;
      const fields = $("builder-condition-fields");
      if (type === "always") {
        fields.innerHTML = `<label><span>Value</span><select id="builder-condition-value"><option value="true">true</option><option value="false">false</option></select></label>`;
      } else if (type === "header_equals") {
        fields.innerHTML = `${inputHtml("builder-condition-name", "Header")} ${inputHtml("builder-condition-value", "Value")}`;
      } else if (type === "request_json_equals" || type === "response_json_equals") {
        fields.innerHTML = `${inputHtml("builder-condition-pointer", "Pointer")} ${inputHtml("builder-condition-json", "Value", "wide")}`;
      } else {
        fields.innerHTML = inputHtml("builder-condition-value", "Value", "wide", type === "estimated_input_tokens_greater_than" ? "number" : "text");
      }
    }

    function renderEffectFields() {
      const effect = $("builder-effect").value;
      const fields = $("builder-effect-fields");
      if (effect === "log") {
        fields.innerHTML = `
          <label><span>Level</span><select id="builder-effect-level"><option value="trace">trace</option><option value="debug">debug</option><option value="info" selected>info</option><option value="warn">warn</option><option value="error">error</option></select></label>
          ${inputHtml("builder-effect-message", "Message")}
        `;
      } else if (effect === "disable_tools") {
        fields.innerHTML = inputHtml("builder-effect-tools", "Tools", "wide");
      } else if (effect === "augment") {
        fields.innerHTML = `
          <label class="wide"><span>Augment mode</span><select id="builder-effect-mode"><option value="append">append</option><option value="prepend">prepend</option><option value="replace">replace</option></select></label>
          <label><span>Role</span><select id="builder-effect-role"><option value="system">system</option><option value="developer">developer</option><option value="user">user</option><option value="assistant">assistant</option><option value="tool">tool</option></select></label>
          ${inputHtml("builder-effect-content", "Content", "wide")}
        `;
      } else {
        fields.innerHTML = inputHtml("builder-effect-reason", "Reason", "wide");
      }
    }

    function renderEffectsList() {
      $("builder-effects-table").innerHTML = table(["Effect", "Details"], state.builderEffects.map((effect, index) => ({
        rowClass: index === state.selectedEffectIndex ? "selected-row" : "",
        cells: [
          `<button class="action" data-builder-effect-index="${index}">${escapeHtml(effect.effect || "effect")}</button>`,
          escapeHtml(effectDetails(effect)),
        ],
      })));
    }

    function inputHtml(id, label, className = "", type = "text") {
      return `<label class="${className}"><span>${label}</span><input id="${id}" type="${type}"></label>`;
    }

    function optionsHtml(options) {
      return options.map(([value, label]) => `<option value="${value}">${label}</option>`).join("");
    }

    function fillBuilderFromPolicy(policy) {
      if (!$("builder-name")) return;

      $("builder-name").value = policy?.name || policyTemplate.name;
      $("builder-phase").value = policy?.phase || policyTemplate.phase;

      const condition = policy?.if || policyTemplate.if;
      const conditionType = firstKnownKey(condition, conditionOptions.map(([value]) => value)) || "missing_header";
      $("builder-condition").value = conditionType;
      renderConditionFields();
      fillConditionFields(conditionType, condition?.[conditionType]);

      state.builderEffects = effectsFromPolicy(policy);
      state.selectedEffectIndex = 0;
      fillSelectedEffectFields();
    }

    function fillConditionFields(type, value) {
      if (type === "always") {
        $("builder-condition-value").value = String(value ?? true);
      } else if (type === "header_equals") {
        $("builder-condition-name").value = value?.name || "";
        $("builder-condition-value").value = value?.value || "";
      } else if (type === "request_json_equals" || type === "response_json_equals") {
        $("builder-condition-pointer").value = value?.pointer || "";
        $("builder-condition-json").value = value?.value === undefined ? "" : JSON.stringify(value.value);
      } else {
        $("builder-condition-value").value = value ?? "";
      }
    }

    function fillEffectFields(effect) {
      if (effect.effect === "log") {
        $("builder-effect-level").value = effect.level || "info";
        $("builder-effect-message").value = effect.message || effect.reason || "";
      } else if (effect.effect === "disable_tools") {
        $("builder-effect-tools").value = (effect.tools || []).join(", ");
      } else if (effect.effect === "augment") {
        const message = effect.messages?.[0] || {};
        $("builder-effect-mode").value = effect.mode || "append";
        $("builder-effect-role").value = message.role || "system";
        $("builder-effect-content").value = message.content || "";
      } else {
        $("builder-effect-reason").value = effect.reason || "";
      }
    }

    function fillSelectedEffectFields() {
      const effect = selectedBuilderEffect();
      $("builder-effect").value = effect.effect || policyTemplate.then.effect;
      renderEffectFields();
      fillEffectFields(effect);
      renderEffectsList();
    }

    function buildPolicyFromBuilder() {
      updateSelectedEffectFromFields();
      const conditionType = $("builder-condition").value;
      return {
        name: $("builder-name").value.trim() || policyTemplate.name,
        phase: $("builder-phase").value,
        if: buildCondition(conditionType),
        then: buildAction(),
      };
    }

    function syncPolicyEditorFromBuilder() {
      $("policy-editor").value = pretty(buildPolicyFromBuilder());
    }

    function buildCondition(type) {
      if (type === "always") {
        return { always: $("builder-condition-value").value === "true" };
      }
      if (type === "header_equals") {
        return { header_equals: { name: $("builder-condition-name").value.trim(), value: $("builder-condition-value").value } };
      }
      if (type === "request_json_equals" || type === "response_json_equals") {
        return {
          [type]: {
            pointer: $("builder-condition-pointer").value.trim(),
            value: parseJsonValue($("builder-condition-json").value),
          },
        };
      }
      if (type === "estimated_input_tokens_greater_than") {
        return { [type]: Number($("builder-condition-value").value || 0) };
      }
      return { [type]: $("builder-condition-value").value };
    }

    function buildEffect(effect) {
      if (effect === "log") {
        return {
          effect,
          level: $("builder-effect-level").value,
          message: $("builder-effect-message").value,
        };
      }
      if (effect === "disable_tools") {
        return {
          effect,
          tools: splitList($("builder-effect-tools").value),
        };
      }
      if (effect === "augment") {
        return {
          effect,
          mode: $("builder-effect-mode").value,
          messages: [{
            role: $("builder-effect-role").value,
            content: $("builder-effect-content").value,
          }],
        };
      }
      return {
        effect,
        reason: $("builder-effect-reason").value,
      };
    }

    function buildAction() {
      const effects = state.builderEffects.length ? state.builderEffects.map(clone) : [clone(policyTemplate.then)];
      if (effects.length === 1) {
        return effects[0];
      }
      return { effects };
    }

    function updateSelectedEffectFromFields() {
      if (!$("builder-effect") || !state.builderEffects.length) return;
      state.builderEffects[state.selectedEffectIndex] = buildEffect($("builder-effect").value);
      renderEffectsList();
    }

    function selectedBuilderEffect() {
      if (!state.builderEffects.length) {
        state.builderEffects = [clone(policyTemplate.then)];
      }
      if (state.selectedEffectIndex >= state.builderEffects.length) {
        state.selectedEffectIndex = state.builderEffects.length - 1;
      }
      return state.builderEffects[state.selectedEffectIndex];
    }

    function effectsFromPolicy(policy) {
      if (Array.isArray(policy?.then?.effects) && policy.then.effects.length) {
        return policy.then.effects.map(clone);
      }
      if (policy?.then?.effect) {
        return [clone(policy.then)];
      }
      return [clone(policyTemplate.then)];
    }

    function defaultEffectFor(effect) {
      if (effect === "log") {
        return { effect, level: "info", message: "Policy matched." };
      }
      if (effect === "disable_tools") {
        return { effect, tools: [] };
      }
      if (effect === "augment") {
        return { effect, mode: "append", messages: [{ role: "system", content: "" }] };
      }
      return { effect, reason: "Request denied by policy." };
    }

    function effectSummary(action) {
      if (Array.isArray(action?.effects)) {
        return action.effects.map((effect) => effect.effect).join(", ");
      }
      return action?.effect || "";
    }

    function effectDetails(effect) {
      if (effect.effect === "log") {
        return effect.message || effect.reason || effect.level || "";
      }
      if (effect.effect === "disable_tools") {
        return (effect.tools || []).join(", ");
      }
      if (effect.effect === "augment") {
        const messages = effect.messages?.map((message) => `${message.role}: ${message.content}`).join(" | ") || "";
        return `${effect.mode || "append"} ${messages}`.trim();
      }
      return effect.reason || "";
    }

    function clone(value) {
      return JSON.parse(JSON.stringify(value));
    }

    function parsePolicyEditor() {
      try {
        return JSON.parse($("policy-editor").value);
      } catch {
        return null;
      }
    }

    function parseJsonValue(value) {
      if (!value.trim()) return null;
      try {
        return JSON.parse(value);
      } catch {
        return value;
      }
    }

    function splitList(value) {
      return value.split(",").map((item) => item.trim()).filter(Boolean);
    }

    function firstKnownKey(value, keys) {
      return keys.find((key) => Object.prototype.hasOwnProperty.call(value || {}, key));
    }

    function table(headers, rows) {
      return `<table><thead><tr>${headers.map((header) => `<th>${header}</th>`).join("")}</tr></thead><tbody>${
        rows.length
          ? rows.map((row) => {
              const cells = Array.isArray(row) ? row : row.cells;
              const rowClass = Array.isArray(row) ? "" : row.rowClass;
              return `<tr class="${escapeHtml(rowClass || "")}">${cells.map((cell) => `<td>${cell}</td>`).join("")}</tr>`;
            }).join("")
          : `<tr><td colspan="${headers.length}" class="muted">No records</td></tr>`
      }</tbody></table>`;
    }

    function shortId(id) {
      return id ? id.slice(0, 8) : "";
    }

    function escapeHtml(value) {
      return String(value)
        .replaceAll("&", "&amp;")
        .replaceAll("<", "&lt;")
        .replaceAll(">", "&gt;")
        .replaceAll('"', "&quot;")
        .replaceAll("'", "&#039;");
    }

    async function establishSession() {
      const response = await fetch("/v1/admin/session");
      if (!response.ok) {
        $("login-screen").classList.remove("hidden");
        $("admin-shell").classList.add("hidden");
        return false;
      }
      state.session = await response.json();
      $("operator-name").textContent = state.session.operator.name;
      $("login-screen").classList.add("hidden");
      $("admin-shell").classList.remove("hidden");
      await refresh();
      return true;
    }

    $("login-form").addEventListener("submit", async (event) => {
      event.preventDefault();
      $("login-error").classList.add("hidden");
      try {
        await fetchJson("/v1/admin/login", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ token: $("login-token").value }),
        });
        $("login-token").value = "";
        await establishSession();
      } catch (error) {
        $("login-error").textContent = formatApiError(error.message);
        $("login-error").classList.remove("hidden");
      }
    });

    document.addEventListener("click", async (event) => {
      const target = event.target.closest("button");
      if (!target) return;

      if (target.dataset.view) {
        state.activeView = target.dataset.view;
        document.querySelectorAll("nav button").forEach((button) => button.classList.toggle("active", button.dataset.view === state.activeView));
        ["requests", "policies", "playground", "tenants"].forEach((view) => $(`${view}-view`).classList.toggle("hidden", view !== state.activeView));
        if (state.activeView === "playground") initializePlayground();
      }

      if (target.id === "refresh") {
        await refresh();
      }

      if (target.id === "logout") {
        await fetch("/v1/admin/logout", { method: "POST" });
        state.session = null;
        $("admin-shell").classList.add("hidden");
        $("login-screen").classList.remove("hidden");
      }

      if (target.id === "create-tenant") {
        await fetchJson("/v1/tenants", {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({ name: $("new-tenant-name").value }),
        });
        $("new-tenant-name").value = "";
        await refresh();
      }

      if (target.id === "create-app" && state.selectedTenantId) {
        await fetchJson(`/v1/tenants/${encodeURIComponent(state.selectedTenantId)}/apps`, {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({ name: $("new-app-name").value }),
        });
        $("new-app-name").value = "";
        await refresh();
      }

      if (target.id === "create-user" && state.selectedTenantId) {
        await fetchJson(`/v1/tenants/${encodeURIComponent(state.selectedTenantId)}/users`, {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({
            external_id: $("new-user-external-id").value,
            display_name: $("new-user-display-name").value || null,
          }),
        });
        $("new-user-external-id").value = "";
        $("new-user-display-name").value = "";
        await refresh();
      }

      if (target.id === "create-key" && state.selectedAppId) {
        const created = await fetchJson(`/v1/apps/${encodeURIComponent(state.selectedAppId)}/keys`, {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({
            tenant_id: state.selectedTenantId,
            name: $("new-key-name").value,
          }),
        });
        $("new-key-name").value = "";
        $("created-key").textContent = created.secret;
        $("created-key").classList.remove("hidden");
        await refresh();
      }

      if (target.dataset.revokeKey && state.selectedAppId) {
        await fetch(`/v1/apps/${encodeURIComponent(state.selectedAppId)}/keys/${encodeURIComponent(target.dataset.revokeKey)}`, { method: "DELETE" });
        await refresh();
      }

      if (target.id === "create-operator") {
        const created = await fetchJson("/v1/operators", {
          method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify({ name: $("new-operator-name").value }),
        });
        $("new-operator-name").value = "";
        $("created-operator-key").textContent = created.secret;
        $("created-operator-key").classList.remove("hidden");
        await refresh();
      }

      if (target.dataset.deactivateOperator) {
        await fetch(`/v1/operators/${encodeURIComponent(target.dataset.deactivateOperator)}`, { method: "DELETE" });
        await refresh();
      }

      if (target.dataset.request) {
        const request = state.requests.find((item) => item.request_id === target.dataset.request);
        state.selectedRequestId = request?.request_id || null;
        $("request-detail").textContent = pretty(request || {});
        renderRequests();
      }

      if (target.dataset.policyId) {
        const record = state.scopedPolicies.find((item) => item.policy_id === target.dataset.policyId);
        const policy = record?.policy;
        $("policy-editor").value = pretty(policy || policyTemplate);
        fillBuilderFromPolicy(policy || policyTemplate);
        $("policy-scope").value = record?.app_id ? "app" : record?.tenant_id ? "tenant" : "global";
        $("policy-tenant").value = record?.tenant_id || "";
        renderPolicyScopeOptions();
        $("policy-app").value = record?.app_id || "";
        state.selectedPolicyId = record?.policy_id || null;
      }

      if (target.id === "builder-to-json") {
        $("policy-editor").value = pretty(buildPolicyFromBuilder());
      }

      if (target.id === "builder-from-json") {
        fillBuilderFromPolicy(parsePolicyEditor() || policyTemplate);
      }

      if (target.dataset.builderEffectIndex) {
        updateSelectedEffectFromFields();
        state.selectedEffectIndex = Number(target.dataset.builderEffectIndex);
        fillSelectedEffectFields();
        syncPolicyEditorFromBuilder();
      }

      if (target.id === "builder-add-effect") {
        updateSelectedEffectFromFields();
        state.builderEffects.push(defaultEffectFor("log"));
        state.selectedEffectIndex = state.builderEffects.length - 1;
        fillSelectedEffectFields();
        syncPolicyEditorFromBuilder();
      }

      if (target.id === "builder-remove-effect") {
        if (state.builderEffects.length > 1) {
          state.builderEffects.splice(state.selectedEffectIndex, 1);
          state.selectedEffectIndex = Math.max(0, state.selectedEffectIndex - 1);
          fillSelectedEffectFields();
          syncPolicyEditorFromBuilder();
        }
      }

      if (target.id === "save-policy") {
        const policy = JSON.parse($("policy-editor").value);
        const scope = $("policy-scope").value;
        await fetchJson("/v1/scoped-policies", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({
            policy_id: state.selectedPolicyId || null,
            tenant_id: scope === "global" ? null : $("policy-tenant").value,
            app_id: scope === "app" ? $("policy-app").value : null,
            policy,
          }),
        });
        state.selectedPolicyId = null;
        await refresh();
      }

      if (target.id === "playground-use-draft") {
        $("playground-policy").value = $("policy-editor").value || pretty(policyTemplate);
      }

      if (target.id === "playground-run") {
        await runPlayground();
      }
    });

    document.addEventListener("change", async (event) => {
      if (event.target.id === "tenant-select") {
        state.selectedTenantId = event.target.value || null;
        state.selectedAppId = null;
        await loadTenantResources();
        renderTenants();
      }
      if (event.target.id === "request-tenant") {
        state.requestTenantId = event.target.value || null;
        await refresh();
      }
      if (event.target.id === "app-select") {
        state.selectedAppId = event.target.value || null;
        state.keys = state.selectedAppId ? await fetchJson(`/v1/apps/${encodeURIComponent(state.selectedAppId)}/keys`) : [];
        renderTenants();
      }
      if (event.target.id === "policy-tenant") {
        const apps = await fetchJson(`/v1/tenants/${encodeURIComponent(event.target.value)}/apps`);
        $("policy-app").innerHTML = apps.map((app) => `<option value="${escapeHtml(app.id)}">${escapeHtml(app.name)}</option>`).join("");
      }
      if (event.target.id === "playground-tenant") {
        const apps = event.target.value ? await fetchJson(`/v1/tenants/${encodeURIComponent(event.target.value)}/apps`) : [];
        $("playground-app").innerHTML = `<option value="">No app</option>${apps.map((app) => `<option value="${escapeHtml(app.id)}">${escapeHtml(app.name)}</option>`).join("")}`;
      }
      if (event.target.id === "builder-condition") {
        renderConditionFields();
      }
      if (event.target.id === "builder-effect") {
        state.builderEffects[state.selectedEffectIndex] = defaultEffectFor(event.target.value);
        renderEffectFields();
        fillEffectFields(selectedBuilderEffect());
      }
      if (event.target.id.startsWith("builder-") && event.target.id !== "builder-from-json" && event.target.id !== "builder-to-json") {
        syncPolicyEditorFromBuilder();
      }
    });

    document.addEventListener("input", (event) => {
      if (event.target.id.startsWith("builder-")) {
        syncPolicyEditorFromBuilder();
      }
    });

    renderBuilderOptions();
    initializePlayground();
    establishSession().catch((error) => {
      $("request-detail").textContent = error.message;
      $("login-screen").classList.remove("hidden");
    });
  </script>
</body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::ADMIN_UI;

    #[test]
    fn admin_ui_includes_policy_playground() {
        assert!(ADMIN_UI.contains("data-view=\"playground\""));
        assert!(ADMIN_UI.contains("id=\"playground-policy\""));
        assert!(ADMIN_UI.contains("id=\"playground-request\""));
        assert!(ADMIN_UI.contains("/v1/playground/evaluate"));
        assert!(ADMIN_UI.contains("id=\"login-screen\""));
        assert!(ADMIN_UI.contains("data-view=\"tenants\""));
        assert!(ADMIN_UI.contains("id=\"created-key\""));
        assert!(ADMIN_UI.contains("/v1/admin/login"));
    }
}

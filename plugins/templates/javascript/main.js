// A Ferret plugin: one JSON-RPC request on stdin, one response on stdout.
const fs = require("fs");
const path = require("path");

function shout(paths) {
  const made = [];
  for (const p of paths) {
    const ext = path.extname(p);
    const target = p.slice(0, p.length - ext.length) + ".upper" + ext;
    fs.writeFileSync(target, fs.readFileSync(p, "utf8").toUpperCase());
    made.push(path.basename(target));
  }
  return { message: "Made " + made.join(", "), refresh: true };
}

function preview(file) {
  return { text: fs.readFileSync(file, "utf8").slice(0, 20000) };
}

function widget() {
  const now = new Date();
  return {
    message: now.toLocaleDateString(undefined, { weekday: "long", day: "numeric" }),
    text: now.toLocaleDateString(undefined, { month: "long", year: "numeric" }),
  };
}

const request = JSON.parse(fs.readFileSync(0, "utf8").split("\n")[0]);
const params = request.params || {};
let reply;
try {
  let result;
  if (request.method === "action/run" && params.action === "shout") result = shout(params.paths);
  else if (request.method === "preview/render") result = preview(params.path);
  else if (request.method === "widget/render") result = widget(params.widget);
  else throw new Error("unknown request: " + request.method);
  reply = { jsonrpc: "2.0", id: request.id, result };
} catch (e) {
  reply = { jsonrpc: "2.0", id: request.id, error: { code: 1, message: String(e.message || e) } };
}
process.stdout.write(JSON.stringify(reply) + "\n");

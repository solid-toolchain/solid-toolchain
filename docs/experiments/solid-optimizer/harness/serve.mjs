// node serve.mjs <dir> <port> [proxyPrefix=http://host:port ...]  static server, /x -> x.html, /x/ -> x/index.html
import { createServer, request } from 'node:http';
import { readFileSync, existsSync, statSync } from 'node:fs';
import { join, extname } from 'node:path';
const [dir, port, ...proxies] = process.argv.slice(2);
const types = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2', '.xml': 'application/xml', '.txt': 'text/plain', '.ico': 'image/x-icon', '.webmanifest': 'application/manifest+json' };
const px = proxies.map((p) => { const i = p.indexOf('='); return [p.slice(0, i), new URL(p.slice(i + 1))]; });
createServer((req, res) => {
  const url = new URL(req.url, 'http://x');
  for (const [prefix, target] of px) if (url.pathname.startsWith(prefix)) {
    const r = request({ host: target.hostname, port: target.port, path: req.url, method: req.method, headers: req.headers }, (pr) => { res.writeHead(pr.statusCode, pr.headers); pr.pipe(res); });
    r.on('error', () => { res.writeHead(502); res.end(); }); req.pipe(r); return;
  }
  let p = decodeURIComponent(url.pathname);
  const cands = [p, p + '.html', join(p, 'index.html')];
  for (const c of cands) { const f = join(dir, c); if (existsSync(f) && statSync(f).isFile()) { res.writeHead(200, { 'content-type': types[extname(f)] || 'application/octet-stream' }); res.end(readFileSync(f)); return; } }
  const nf = join(dir, '404.html'); res.writeHead(404, { 'content-type': 'text/html' }); res.end(existsSync(nf) ? readFileSync(nf) : 'not found');
}).listen(+port, () => console.log('listening', port));

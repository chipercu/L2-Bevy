import https from 'node:https';
import fs from 'node:fs';
import path from 'node:path';
import { createGzip } from 'node:zlib';
import { fileURLToPath } from 'node:url';

process.title = 'l2-bevy-server';

const project = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const root = path.join(project, 'web');
const assets = path.join(project, 'assets');
const port = Number(process.env.VITE_DEV_PORT || process.env.PORT || 8030);
const bindHost = '0.0.0.0';
const publicHost = process.env.VITE_PUBLIC_HOST || 'fuzzy-app.ru';
const sslDir = process.env.VITE_SSL_DIR || 'C:/Users/chipe/Desktop/SSL-SERT/ssl-fuzzy-app';

const types = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.bin': 'application/octet-stream',
  '.png': 'image/png',
  '.ktx2': 'application/octet-stream',
};

function inside(base, file) {
  const rootResolved = path.resolve(base);
  const target = path.resolve(file);
  return target === rootResolved || target.startsWith(rootResolved + path.sep);
}

function locate(urlPath) {
  const rel = decodeURIComponent(urlPath.split('?')[0]);
  if (rel === '/assets' || rel.startsWith('/assets/')) {
    const tail = rel.slice('/assets/'.length);
    const file = path.resolve(assets, tail);
    return inside(assets, file) ? file : null;
  }
  const page = rel === '/' ? '/index.html' : rel;
  const file = path.resolve(root, '.' + page);
  return inside(root, file) ? file : null;
}

function readCert(name) {
  const file = path.join(sslDir, name);
  if (!fs.existsSync(file)) {
    console.error(`[l2-bevy] нет сертификата ${file}`);
    process.exit(1);
  }
  return fs.readFileSync(file);
}

/** Как у l2-client: COOP/COEP на случай SharedArrayBuffer / workers. */
const isolationHeaders = {
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Embedder-Policy': 'require-corp',
  'Cross-Origin-Resource-Policy': 'same-origin',
};

function send(req, res) {
  if (req.method === 'GET' && (req.url === '/favicon.ico' || req.url === '/favicon.png')) {
    res.writeHead(204);
    res.end();
    return;
  }
  const file = locate(req.url || '/');
  if (!file) {
    res.writeHead(403);
    res.end();
    return;
  }
  fs.stat(file, (err, stat) => {
    if (err || !stat.isFile()) {
      res.writeHead(404);
      res.end(req.method === 'HEAD' ? undefined : 'not found');
      return;
    }
    const type = types[path.extname(file).toLowerCase()] || 'application/octet-stream';
    const compress = path.extname(file) === '.wasm' && (req.headers['accept-encoding'] || '').split(',').some(v => v.trim().toLowerCase() === 'gzip');
    res.writeHead(200, {
      'Content-Type': type,
      ...(compress ? {'Content-Encoding': 'gzip'} : {'Content-Length': stat.size}),
      ...(path.extname(file) === '.wasm' ? {'Vary': 'Accept-Encoding'} : {}),
      'Cache-Control': 'no-cache',
      ...isolationHeaders,
    });
    if (req.method === 'HEAD') {
      res.end();
      return;
    }
    const stream = fs.createReadStream(file);
    stream.on('error', () => {
      res.destroy();
    });
    if (compress) {
      const gzip = createGzip({ level: 1 });
      gzip.on('error', () => res.destroy());
      res.on('close', () => { stream.destroy(); gzip.destroy(); });
      stream.pipe(gzip).pipe(res);
    } else stream.pipe(res);
  });
}

const server = https.createServer(
  {
    key: readCert('certificate.key'),
    cert: readCert('certificate.crt'),
    ca: readCert('certificate_ca.crt'),
  },
  send,
);

server.on('error', (err) => {
  console.error(`[l2-bevy] ${err.message}`);
  process.exit(1);
});

fs.mkdirSync(assets, { recursive: true });

server.listen(port, bindHost, () => {
  console.log(`[l2-bevy] https://${publicHost}/`);
  console.log(`[l2-bevy] listen ${bindHost}:${port}`);
  console.log(`[l2-bevy] page ${root}`);
  console.log(`[l2-bevy] assets ${assets}`);
});

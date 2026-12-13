import { createReadStream } from 'node:fs';
import { realpath, stat } from 'node:fs/promises';
import { createServer } from 'node:http';
import path from 'node:path';

const TIPOS = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
};

function responder(res, estado, cuerpo) {
  res.writeHead(estado, { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store' });
  res.end(cuerpo);
}

// Serve the built assets, not the repository or the user's filesystem.
export async function servirDirectorio(directorio) {
  const raiz = await realpath(directorio);
  const dentro = ruta => {
    const relativa = path.relative(raiz, ruta);
    return relativa !== '..' && !relativa.startsWith(`..${path.sep}`) && !path.isAbsolute(relativa);
  };
  const server = createServer(async (req, res) => {
    if (req.method !== 'GET' && req.method !== 'HEAD') return responder(res, 405, 'Método no permitido');

    let nombre;
    try {
      nombre = decodeURIComponent(new URL(req.url, 'http://127.0.0.1').pathname);
    } catch {
      return responder(res, 400, 'Ruta no válida');
    }
    if (nombre.includes('\0')) return responder(res, 400, 'Ruta no válida');

    const destino = path.resolve(raiz, nombre === '/' ? 'index.html' : `.${nombre}`);
    if (!dentro(destino)) return responder(res, 403, 'Fuera del directorio servido');

    try {
      const ruta = await realpath(destino);
      if (!dentro(ruta)) return responder(res, 403, 'Fuera del directorio servido');
      const info = await stat(ruta);
      if (!info.isFile()) return responder(res, 404, 'No encontrado');
      res.writeHead(200, {
        'content-type': TIPOS[path.extname(ruta).toLowerCase()] ?? 'application/octet-stream',
        'content-length': info.size,
        'cache-control': 'no-store',
      });
      if (req.method === 'HEAD') return res.end();
      createReadStream(ruta).on('error', () => res.destroy()).pipe(res);
    } catch {
      if (res.headersSent) res.destroy();
      else responder(res, 404, 'No encontrado');
    }
  });

  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      server.off('error', reject);
      resolve();
    });
  });
  return {
    base: `http://127.0.0.1:${server.address().port}`,
    parar: () => new Promise((resolve, reject) => {
      server.close(error => error ? reject(error) : resolve());
      server.closeAllConnections();
    }),
  };
}

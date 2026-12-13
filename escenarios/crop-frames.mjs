// Unpainted frames for named elements in a screenshot. Try each proposed crop in
// order and reject the capture if no frame meets the geometry and legibility checks.
//
// A candidate contains its selector(s), an optional margin and minimum margin,
// and whether to centre it, frame only its painted content or check text size.
const MARGEN = 8;
// Pixel-quality thresholds: edges, standard deviation, bright fraction and empty strip.
const UMBRALES = { bordes: .02, desviacion: 10, claro: .06, vacio: .45, brillo: 150 };
// Allow for rounding when the published image is measured independently.
const HOLGURA_QA = { bordes: 1.02, desviacion: 1.02, claro: .98, vacio: .98 };
// Free space between painted content and the edge of a crop (the QA flags ink that touches an edge).
const HOLGURA_TINTA = 3;
// Largest crop each class allows: the 950 × 1010 fitted box at its minimum scale (1.9× for `app`, 0.5× for `emision`).
const LIMITES = { app: { ancho: 950 / 1.9, alto: 1010 / 1.9 }, emision: { ancho: 950 / .5, alto: 1010 / .5 } };
// Body minimum from the capture legibility check, projected at the start of the fitted crop's push-in.
const CUERPO_MINIMO_PX = 34, ESCALA_INICIAL = .94;
const ATRIBUTO = 'data-recorte';

const selectorMarco = nombre => `[${ATRIBUTO}="${nombre}"]`;

const normalizar = margen => {
  const m = margen ?? MARGEN;
  if (typeof m === 'number') return { arriba: m, abajo: m, izquierda: m, derecha: m };
  const x = m.x ?? 0, y = m.y ?? 0;
  return { arriba: m.arriba ?? y, abajo: m.abajo ?? y, izquierda: m.izquierda ?? x, derecha: m.derecha ?? x };
};

// ---- in the page ---------------------------------------------------------------------------------------------------
// (Playwright serialises these functions: each one must be self-contained.)

// The box of each candidate, in CSS px of the page: the base (elements or their content) grown by the margin as far as it can
// without cutting text or a control, inside the clip and the size limit; `{ ok: false, motivo }` when it cannot be done.
function geometria({ candidatos, clip, limite, holgura, atributo, cuerpoMinimo, escalaInicial }) {
  const captura = { left: clip.x, top: clip.y, right: clip.x + clip.width, bottom: clip.y + clip.height };
  const cruza = (a, b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
  const dentro = (a, b, m = 0) => a.left + m <= b.left && a.top + m <= b.top && a.right - m >= b.right && a.bottom - m >= b.bottom;
  const caja = r => ({ left: r.left, top: r.top, right: r.right, bottom: r.bottom });
  const unir = lista => lista.reduce((u, r) => ({ left: Math.min(u.left, r.left), top: Math.min(u.top, r.top),
    right: Math.max(u.right, r.right), bottom: Math.max(u.bottom, r.bottom) }));
  // Ignore collapsed, hidden and transparent content.
  const visible = el => {
    let sonda = el;
    while (sonda && getComputedStyle(sonda).display === 'contents') sonda = sonda.parentElement;
    if (sonda && sonda.checkVisibility && !sonda.checkVisibility()) return false;
    for (let n = el; n; n = n.parentElement) {
      const css = getComputedStyle(n);
      if (css.display === 'none' || css.visibility === 'hidden' || Number(css.opacity) === 0) return false;
    }
    return true;
  };
  // What a crop must not cut: every text line, and every small control or graphic (the QA reads those as glyphs).
  const hojas = [];
  const recorrido = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let nodo; (nodo = recorrido.nextNode());) {
    const padre = nodo.parentElement;
    if (!nodo.textContent.trim() || !padre || padre.closest(`[${atributo}]`) || !visible(padre)) continue;
    const rango = document.createRange(); rango.selectNodeContents(nodo);
    const texto = nodo.textContent.trim(), fuente = parseFloat(getComputedStyle(padre).fontSize);
    for (const r of rango.getClientRects()) if (r.width && r.height) hojas.push({ ...caja(r), el: padre, texto, fuente });
  }
  // The harness measures the value of a form field as text whatever its size; any other control or graphic only when it is as
  // small as a glyph (the QA ignores larger boxes: they are outlines, not ink).
  const controles = 'svg, img, canvas, video, input, textarea, select, button, [role=switch], [role=radio], [role=checkbox], [role=slider]';
  for (const el of document.querySelectorAll(controles)) {
    if (el.closest(`[${atributo}]`) || !visible(el)) continue;
    const r = el.getBoundingClientRect();
    const campo = el.matches('input, textarea, select');
    const texto = campo ? (el.selectedOptions?.[0]?.textContent || el.value || el.placeholder || '').trim() : '';
    if (r.width && r.height && (campo || (r.width <= 48 && r.height <= 66))) hojas.push({ ...caja(r), el,
      texto, fuente: texto ? parseFloat(getComputedStyle(el).fontSize) : 0 });
  }

  return candidatos.map(({ elementos, contenido, margen, margenMinimo, centrado, legible }) => {
    const cajas = elementos.filter(visible).map(el => ({ el, ...caja(el.getBoundingClientRect()) })).filter(r => r.right > r.left && r.bottom > r.top);
    if (!cajas.length) return { ok: false, motivo: 'sin elemento visible' };
    let base = unir(cajas);
    if (contenido) {
      const propias = hojas.filter(h => cajas.some(c => c.el.contains(h.el) && cruza(c, h)));
      if (propias.length) {
        // If a mobile close-up explicitly selects a keycap or a button, keep its outline as well as its text.
        const controles = legible ? cajas.filter(c => c.el.matches('button, [role=button], kbd')) : [];
        base = unir([...propias, ...controles]);
      }
    }
    if (margenMinimo && !dentro(captura, base, margenMinimo))
      return { ok: false, motivo: 'la caja y su margen mínimo no caben en la captura' };
    const crecida = g => ({ left: base.left - g.izquierda, top: base.top - g.arriba, right: base.right + g.derecha, bottom: base.bottom + g.abajo });
    const recorte = c => ({ left: Math.max(c.left, captura.left), top: Math.max(c.top, captura.top),
      right: Math.min(c.right, captura.right), bottom: Math.min(c.bottom, captura.bottom) });
    const g = Object.fromEntries(Object.entries(margen).map(([lado, px]) => [lado, Math.max(px, margenMinimo)]));
    for (let paso = 0; paso < 400; paso++) {
      const c = recorte(crecida(g));
      const redondeada = { left: Math.floor(c.left), top: Math.floor(c.top), right: Math.ceil(c.right), bottom: Math.ceil(c.bottom) };
      const ancho = redondeada.right - redondeada.left, alto = redondeada.bottom - redondeada.top;
      const mala = hojas.find(h => cruza(redondeada, h) && !dentro(redondeada, h, holgura));
      if (!mala && ancho <= limite.ancho && alto <= limite.alto) {
        let final = redondeada;
        if (centrado) {
          const mx = Math.max(0, Math.min(base.left - c.left, c.right - base.right)), my = Math.max(0, Math.min(base.top - c.top, c.bottom - base.bottom));
          final = { left: Math.floor(base.left - mx), top: Math.floor(base.top - my), right: Math.ceil(base.right + mx), bottom: Math.ceil(base.bottom + my) };
        }
        const width = final.right - final.left, height = final.bottom - final.top;
        if (legible) {
          const escala = escalaInicial * Math.min(950 / width, 1010 / height);
          const pequena = hojas.find(h => h.texto && cruza(final, h) && h.fuente * escala < cuerpoMinimo - 1e-6);
          if (pequena) return { ok: false, motivo: `«${pequena.texto.slice(0, 60)}» queda a ${(pequena.fuente * escala).toFixed(1)} px (mínimo ${cuerpoMinimo} px)` };
        }
        return { ok: true, caja: { x: final.left, y: final.top, width, height } };
      }
      // Back off on the sides that touch the offending content or exceed the size, one px at a time.
      const lados = new Set();
      if (mala) {
        if (mala.left < redondeada.left + holgura) lados.add('izquierda');
        if (mala.right > redondeada.right - holgura) lados.add('derecha');
        if (mala.top < redondeada.top + holgura) lados.add('arriba');
        if (mala.bottom > redondeada.bottom - holgura) lados.add('abajo');
      }
      if (ancho > limite.ancho) { lados.add('izquierda'); lados.add('derecha'); }
      if (alto > limite.alto) { lados.add('arriba'); lados.add('abajo'); }
      if (![...lados].some(l => g[l] > margenMinimo)) {
        return { ok: false, motivo: mala ? `la caja cortaría o rozaría «${(mala.el.textContent || mala.el.tagName).trim().slice(0, 30)}»` : 'la caja no cabe en el tamaño legible' };
      }
      for (const l of lados) g[l] = Math.max(margenMinimo, g[l] - 1);
    }
    return { ok: false, motivo: 'sin solución' };
  });
}

// Measure edge density, luminance deviation, bright fraction and the longest strip
// without an edge in the central 60 % of each candidate. Downsample to at most 900 px.
async function medir({ png, cajas, ancho, umbrales }) {
  const binario = atob(png), bytes = new Uint8Array(binario.length);
  for (let i = 0; i < binario.length; i++) bytes[i] = binario.charCodeAt(i);
  const bitmap = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
  const lienzo = document.createElement('canvas'); lienzo.width = bitmap.width; lienzo.height = bitmap.height;
  const contexto = lienzo.getContext('2d'); contexto.drawImage(bitmap, 0, 0);
  const datos = contexto.getImageData(0, 0, bitmap.width, bitmap.height).data;
  const fuente = { ancho: bitmap.width, alto: bitmap.height };
  bitmap.close();
  // PIL's BOX resize: each output pixel averages the input pixels whose centres fall in its window (weights normalised).
  const coeficientes = (entrada, salida) => {
    const escala = entrada / salida, soporte = escala / 2, lista = [];
    for (let i = 0; i < salida; i++) {
      const centro = (i + .5) * escala;
      const min = Math.max(0, Math.trunc(centro - soporte + .5)), max = Math.min(entrada, Math.trunc(centro + soporte + .5));
      const pesos = [];
      let suma = 0;
      for (let x = min; x < max; x++) { const v = (x + .5 - centro) / escala, w = v > -.5 && v <= .5 ? 1 : 0; pesos.push(w); suma += w; }
      lista.push({ min, pesos: suma ? pesos.map(w => w / suma) : pesos });
    }
    return lista;
  };
  let rgb = new Uint8Array(fuente.ancho * fuente.alto * 3);
  for (let i = 0, j = 0; i < datos.length; i += 4, j += 3) {
    const a = datos[i + 3];
    for (let c = 0; c < 3; c++) rgb[j + c] = a === 255 ? datos[i + c] : Math.round((a * datos[i + c] + (255 - a) * [21, 23, 27][c]) / 255);
  }
  // Python's round() goes to the even neighbour on an exact .5.
  const redondeoPar = v => { const r = Math.round(v); return Math.abs(v % 1) === .5 && r % 2 ? r - 1 : r; };
  let W = fuente.ancho, H = fuente.alto;
  if (W > 900) {
    const nuevoAncho = 900, nuevoAlto = Math.max(1, redondeoPar(H * 900 / W));
    const horizontal = new Uint8Array(nuevoAncho * H * 3);
    for (const [x, { min, pesos }] of coeficientes(W, nuevoAncho).entries()) {
      for (let y = 0; y < H; y++) for (let c = 0; c < 3; c++) {
        let s = 0;
        for (let k = 0; k < pesos.length; k++) s += rgb[(y * W + min + k) * 3 + c] * pesos[k];
        horizontal[(y * nuevoAncho + x) * 3 + c] = Math.min(255, Math.floor(s + .5 + 1e-9));
      }
    }
    const vertical = new Uint8Array(nuevoAncho * nuevoAlto * 3);
    for (const [y, { min, pesos }] of coeficientes(H, nuevoAlto).entries()) {
      for (let x = 0; x < nuevoAncho; x++) for (let c = 0; c < 3; c++) {
        let s = 0;
        for (let k = 0; k < pesos.length; k++) s += horizontal[((min + k) * nuevoAncho + x) * 3 + c] * pesos[k];
        vertical[(y * nuevoAncho + x) * 3 + c] = Math.min(255, Math.floor(s + .5 + 1e-9));
      }
    }
    rgb = vertical; W = nuevoAncho; H = nuevoAlto;
  }
  const L = new Float64Array(W * H);
  for (let i = 0; i < W * H; i++) L[i] = (rgb[i * 3] * 19595 + rgb[i * 3 + 1] * 38470 + rgb[i * 3 + 2] * 7471 + 0x8000) >> 16;
  const k = W / ancho;
  const mayorRacha = banderas => { let mejor = 0, racha = 0; for (const b of banderas) { racha = b ? 0 : racha + 1; mejor = Math.max(mejor, racha); } return mejor; };
  return cajas.map(([bx, by, bw, bh]) => {
    const x0 = Math.max(0, Math.trunc(bx * k)), y0 = Math.max(0, Math.trunc(by * k));
    const x1 = Math.min(W, Math.ceil((bx + bw) * k)), y1 = Math.min(H, Math.ceil((by + bh) * k));
    const w = x1 - x0, h = y1 - y0;
    if (h < 3 || w < 3) return { bordes: 0, desviacion: 0, claro: 0, vacio: 1, ok: false };
    const v = (x, y) => L[(y0 + y) * W + x0 + x];
    let bordes = 0, suma = 0, claros = 0;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      const p = v(x, y);
      suma += p;
      if (p > umbrales.brillo) claros++;
      if (y < h - 1 && x < w - 1 && (Math.abs(v(x + 1, y) - p) > 14 || Math.abs(v(x, y + 1) - p) > 14)) bordes++;
    }
    const media = suma / (w * h);
    let varianza = 0;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) varianza += (v(x, y) - media) ** 2;
    const baldosa = Math.max(4, redondeoPar(16 * k));
    const claro = Math.floor(h / baldosa) < 1 || Math.floor(w / baldosa) < 1 ? 0 : claros / (w * h);
    // Only the central 60 %; the longest continuous strip, as a fraction of the crop, without an edge.
    const c0 = Math.trunc(w * .2), c1 = Math.trunc(w * .8) + 1, r0 = Math.trunc(h * .2), r1 = Math.trunc(h * .8) + 1;
    const filas = [], columnas = [];
    for (let y = 0; y < h; y++) { let borde = false; for (let x = c0; x < c1 - 1 && !borde; x++) borde = Math.abs(v(x + 1, y) - v(x, y)) > 8; filas.push(borde); }
    for (let x = 0; x < w; x++) { let borde = false; for (let y = r0; y < r1 - 1 && !borde; y++) borde = Math.abs(v(x, y + 1) - v(x, y)) > 8; columnas.push(borde); }
    const vacio = Math.max(mayorRacha(filas) / h, mayorRacha(columnas) / w);
    const medidas = { bordes: bordes / ((h - 1) * (w - 1)), desviacion: Math.sqrt(varianza / (w * h)), claro, vacio };
    return { ...medidas, ok: medidas.bordes >= umbrales.bordes && medidas.desviacion >= umbrales.desviacion &&
      medidas.claro <= umbrales.claro && medidas.vacio <= umbrales.vacio };
  });
}

function quitarMarcos(atributo) { for (const el of document.querySelectorAll(`[${atributo}]`)) el.remove(); }

function instalarMarcos({ marcos, atributo }) {
  for (const [nombre, c] of Object.entries(marcos)) {
    const el = document.createElement('div');
    el.setAttribute(atributo, nombre);
    el.setAttribute('aria-hidden', 'true');
    // Transparent and inert: it paints nothing and takes no pointer events, so the screenshot and the app are untouched.
    el.style.cssText = `position:fixed;left:${c.x}px;top:${c.y}px;width:${c.width}px;height:${c.height}px;margin:0;padding:0;border:0;background:transparent;pointer-events:none`;
    document.body.append(el);
  }
}

// ---- in node -------------------------------------------------------------------------------------------------------

// Boxes are CSS pixels relative to the PNG clip.
async function medirCajas(page, png, cajas, ancho, umbrales = UMBRALES) {
  return page.evaluate(medir, { png: png.toString('base64'), cajas, ancho, umbrales });
}

const aceptable = m => m.ok && m.bordes >= UMBRALES.bordes * HOLGURA_QA.bordes && m.desviacion >= UMBRALES.desviacion * HOLGURA_QA.desviacion &&
  m.claro <= UMBRALES.claro * HOLGURA_QA.claro && m.vacio <= UMBRALES.vacio * HOLGURA_QA.vacio;
const cifras = m => `bordes ${m.bordes.toFixed(3)}, desviación ${m.desviacion.toFixed(1)}, claro ${m.claro.toFixed(3)}, vacío ${m.vacio.toFixed(3)}`;

// `especificaciones`: name → selector (kept as it is) or name → list of candidates (becomes the selector of its frame). Returns
// the `elementos` for `Rec.foto`. `clip` is the one `Rec.foto` will use; `clase` is the legibility class of the screen.
export async function encuadrar(page, clip, especificaciones, { clase = 'app', registrar = console.log } = {}) {
  await page.evaluate(quitarMarcos, ATRIBUTO);
  // A name with neither a selector nor candidates (a mistyped key of a table) would silently drop its target from the capture.
  for (const [nombre, valor] of Object.entries(especificaciones)) {
    if (typeof valor !== 'string' && !(Array.isArray(valor) && valor.length)) throw new Error(`recorte «${nombre}»: se esperaba un selector o una lista de candidatos`);
  }
  const nombres = Object.keys(especificaciones).filter(nombre => Array.isArray(especificaciones[nombre]));
  const elementos = Object.fromEntries(Object.entries(especificaciones).filter(([, valor]) => typeof valor === 'string'));
  if (!nombres.length) return elementos;
  const limite = LIMITES[clase];
  if (!limite) throw new Error(`clase de captura desconocida: ${clase}`);
  const pedidos = [];
  for (const nombre of nombres) {
    for (const [orden, candidato] of especificaciones[nombre].entries()) {
      const selectores = [candidato.de].flat();
      const manejadores = (await Promise.all(selectores.map(selector => page.locator(selector).elementHandles()))).flat();
      pedidos.push({ nombre, orden, elementos: manejadores, contenido: candidato.ajustar === 'contenido',
        margen: normalizar(candidato.margen), margenMinimo: candidato.margenMinimo ?? 0, centrado: !!candidato.centrado, legible: !!candidato.legible });
    }
  }
  const cajas = await page.evaluate(geometria, { candidatos: pedidos.map(({ nombre, orden, ...pedido }) => pedido),
    clip, limite, holgura: HOLGURA_TINTA, atributo: ATRIBUTO, cuerpoMinimo: CUERPO_MINIMO_PX, escalaInicial: ESCALA_INICIAL });
  const completos = pedidos.map((pedido, i) => ({ nombre: pedido.nombre, orden: pedido.orden, ...cajas[i] }));
  // One screenshot of the state, taken like `Rec.foto` takes its own, measured for every candidate that has a box.
  const viables = completos.filter(pedido => pedido.ok);
  if (viables.length) {
    const imagen = await page.screenshot({ clip, animations: 'disabled' });
    const medidas = await medirCajas(page, imagen, viables.map(({ caja }) => [caja.x - clip.x, caja.y - clip.y, caja.width, caja.height]), clip.width);
    viables.forEach((pedido, i) => { pedido.medidas = medidas[i]; });
  }
  const marcos = {};
  for (const nombre of nombres) {
    const propios = completos.filter(pedido => pedido.nombre === nombre);
    const elegido = propios.find(pedido => pedido.ok && aceptable(pedido.medidas));
    if (!elegido) {
      const detalle = propios.map(pedido => `  candidato ${pedido.orden + 1}: ` +
        (pedido.ok ? `${pedido.caja.width}×${pedido.caja.height} px, ${cifras(pedido.medidas)}` : pedido.motivo)).join('\n');
      const error = new Error(`el recorte «${nombre}» no cumple los controles de captura con ninguno de sus candidatos:\n${detalle}`);
      error.stack = error.message;
      throw error;
    }
    marcos[nombre] = elegido.caja;
    elementos[nombre] = selectorMarco(nombre);
    registrar(`recorte ${nombre}: candidato ${elegido.orden + 1} de ${propios.length}, ${elegido.caja.width}×${elegido.caja.height} px (${cifras(elegido.medidas)})`);
  }
  await page.evaluate(instalarMarcos, { marcos, atributo: ATRIBUTO });
  return elementos;
}

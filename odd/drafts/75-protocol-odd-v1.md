<!-- odd-roadmap: proposal=nexo-roadmap-v1.11 operation=i-widget-protocol-odd-v1 -->

## Revisión del alcance y Plan ODD (v1)

Diseño cerrado en #74 (`docs/widget.md`) y widget integrado en #110. Decisiones del mantenedor sobre las preguntas abiertas de `docs/widget.md`:

1. **Acción con la app cerrada**: el hub abre la app, guarda la acción y la entrega cuando la app se registra con esa acción disponible, con un límite de unos 20 s.
2. **Acciones conocidas sin abrir la app**: se declaran en el catálogo, con una lista opcional `{id, label}` por app. Las apps locales siguen usando la caché del último menú visto.
3. **Resultado de la acción**: un mensaje nuevo de la app con el resultado de cada `action`, que el widget muestra como éxito o error.
4. **Extras**: ícono y grupo opcionales por acción, e id de protocolo opcional para las apps locales.

Todo se añade como **capacidades y campos opcionales sin subir `PROTOCOL_VERSION`**: los receptores ignoran los campos y capacidades desconocidos (`docs/protocol.md` §7). Las apps y hubs actuales siguen funcionando sin cambios.

## Alcance
- Incluye:
  - **Protocolo** (`egdev6/tauri-plugin-nexo`, crate `nexo-protocol`):
    - capacidad `action_result` y mensaje `action_result {item_id, ok, message?}`, de la app al hub;
    - campos opcionales `icon` y `group` en los ítems de `menu`;
    - especificación de la entrega diferida: el hub reenvía `action` justo después del `register` y el `menu` que contienen el ítem.
  - **Plugin** (`tauri-plugin-nexo`): API para responder con `action_result` y para declarar `icon`/`group`; release `v0.2.0` del plugin y del crate.
  - **Catálogo v4** (`crates/nexo-catalog`): campo opcional `actions: [{id, label, icon?, group?}]` por app, con validación y fixtures.
  - **Hub** (Nexo):
    - cola de acciones pendientes por app con límite de tiempo, entregada al registrar;
    - recepción de `action_result`;
    - acciones del catálogo para las apps no conectadas, con prioridad del catálogo sobre la caché;
    - `icon`/`group` en el widget;
    - id de protocolo opcional al añadir o editar una app local, para unir su baldosa con su conexión.
  - **Widget**: ejecutar una acción de una app cerrada (abrir, «Abriendo…», entrega y resultado), mostrar el resultado de `action_result` y agrupar acciones.
  - **Documentación**: `docs/protocol.md`, `docs/catalog.md` y `docs/widget.md`.
- Excluye:
  - las acciones concretas de cada app (#77);
  - lanzar apps con argumentos;
  - cambios en el diseño visual del widget más allá de mostrar el resultado, el ícono y el grupo.

## Dependencias
- #74 y #76: resueltas.
- `egdev6/tauri-plugin-nexo`: el hub consume `nexo-protocol` por tag de git (`v0.1.1`). El hub no puede adoptar los tipos nuevos hasta que se publique `v0.2.0`.
- #83 (catálogo v4 por sistema operativo): independiente. El campo `actions` es aditivo y no la bloquea.

## Criterios de aceptación
- [ ] `nexo-protocol` y `tauri-plugin-nexo` `v0.2.0` publicados, con `action_result`, `icon` y `group` documentados y testeados; una app con el plugin `v0.1.x` sigue funcionando con el hub nuevo, y al revés.
- [ ] Con una app cerrada, elegir una acción en el widget abre la app y la acción se ejecuta una sola vez cuando la app se registra. Si no llega a tiempo, el widget lo indica y no se envía nada después.
- [ ] Una app con `action_result` muestra éxito o error en el widget; una app sin esa capacidad se comporta como hoy.
- [ ] Las acciones del catálogo aparecen en Ajustes › Widget y en el widget sin haber abierto nunca la app, y se pueden activar o desactivar.
- [ ] Los ítems con `icon`/`group` se muestran agrupados y con ícono en el widget.
- [ ] Una app local con id de protocolo se muestra como una sola entrada (baldosa y conexión unidas).
- [ ] `docs/protocol.md`, `docs/catalog.md` y `docs/widget.md` reflejan los cambios.

## Comprobaciones
- Plugin: `cargo fmt`, `cargo clippy -D warnings` y `cargo test` en el repo del plugin, con tests de serialización y compatibilidad de los mensajes nuevos con apps y hubs `v0.1.x`.
- Nexo: `scripts/check.sh --windows`, que cubre fmt, clippy, tests de Rust en Linux y en Windows nativo, biome, tsc, ds:doctor, vitest y build.
- Prueba manual en Windows con una app de ejemplo del plugin: acción con la app cerrada, resultado correcto y con error, y app sin `action_result`.

## Plan ODD

| Fase | Resultado | Dependencias | Validación | Condición de salida |
| --- | --- | --- | --- | --- |
| 1. Protocolo y plugin | Mensajes y campos nuevos en `nexo-protocol`, API del plugin, docs del plugin | — | Tests de serialización y compatibilidad; CI del plugin | PR del plugin integrada y `v0.2.0` publicada |
| 2. Catálogo | Campo `actions` en el catálogo v4 con validación, fixtures y `docs/catalog.md` | — (paralela a la 1) | Tests de `nexo-catalog` (Rust y parser TS) | Esquema y parsers aceptan y validan `actions` |
| 3. Hub | Adopción de `v0.2.0`, cola de entrega diferida, `action_result`, acciones del catálogo, id en apps locales | Fases 1 y 2 | `scripts/check.sh --windows`; tests de la cola (una entrega, límite de tiempo, app que cambia el menú) | Checks en verde |
| 4. Widget y cierre | Flujo de app cerrada con entrega, resultado, íconos y grupos; docs; prueba manual | Fase 3 | Prueba manual en Windows con la app de ejemplo | Criterios marcados y PR en Nexo |

## Coordinación
Milestone «Widget de acciones rápidas», orden 2. Al empezar explícitamente, se asigna al mantenedor y se verifican las issues y PR relacionadas en los dos repos.
Estado: planificada. Pasa a «lista para contribuir» cuando se apruebe esta revisión.

## Entrega
- Dos PR: una en `egdev6/tauri-plugin-nexo`, con el tag `v0.2.0` tras la integración, y otra en Nexo con `Closes #75`.
- La PR de Nexo sigue CONTRIBUTING y la plantilla de PR, con los comandos ejecutados y sus resultados.
- La integración no es automática: la decide el mantenedor.

import { readFile, writeFile } from 'node:fs/promises';
import { renderSystemMd } from '@egdev/system';
import { getDesignSystemCommit } from './check-design-system-mcp.mjs';

const commit = getDesignSystemCommit();
const artifact = JSON.parse(await readFile(new URL(import.meta.resolve('@egdev/system/design-system.json')), 'utf8'));
const header = `<!-- Generated from EGDEV design system ${commit}; regenerate: \`node apps/hub/scripts/sync-design-system-md.mjs\` (from repository root). -->\n\n`;
const markdown = renderSystemMd(artifact);
await writeFile(new URL('../../../design/system.md', import.meta.url), header + markdown);

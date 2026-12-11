import { expect, it } from 'vitest';
import contract from '../../../capabilities.json';
import packageJson from '../package.json';
import { validateCapabilities } from '../scripts/vendor/kede/validate.mjs';

// The Rust test `capabilities_contract_tests` generates capabilities.json from code and checks it
// stays in sync; this test validates it against the common EGDEV v1 schema with Kede's validator.
it('the capability contract is valid against the common v1 schema', () => {
  expect(validateCapabilities(contract)).toEqual([]);
  expect(contract.format).toBe('nexo.capabilities/v1');
});

it('the capability contract carries the hub version', () => {
  expect(contract.version).toBe(packageJson.version);
});

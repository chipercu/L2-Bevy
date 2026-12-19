import {existsSync} from 'node:fs';

// Keep old replay commands working. A freshly generated fixture takes priority.
export function bspFixture(relative) {
  const current = 'target/' + relative;
  return existsSync(current) ? current : 'data/local-archive/bsp-research/' + relative;
}

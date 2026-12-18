import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';

const archive = '/archive/2026-12-15';
const pages = ['census', 'growth', 'frontiers', 'balance', 'stability', 'physics'];

test('the original 33 downloads retain their filenames and exact contents', () => {
  const dir = 'static' + archive + '/data/';
  const files = readdirSync(dir).sort();
  assert.equal(files.length, 33);
  const hash = createHash('sha256');
  for (const file of files) hash.update(file + '\0').update(readFileSync(dir + file));
  assert.equal(hash.digest('hex'), '1b6081cc25cc02f4731f566ce95e14455458af35532a8e9c2a6ead55ba1782f4');
});

test('editions switch in both directions and keep downloads, charts and seeds separate', () => {
  for (const page of pages) {
    for (const root of ['', archive]) {
      const path = 'static' + root + '/' + page;
      const html = readFileSync(path + '.html', 'utf8');
      const other = root ? '' : archive;
      assert.ok(html.includes('href="' + other + '/' + page + '"'), path);
      if (root) assert.match(html, /noindex/);
      for (const [, link] of html.matchAll(/href="(\/[^"]+)"/g)) {
        if (link.includes('/data/')) assert.ok(link.startsWith(root + '/data/'), link);
        if (!root && link.includes('seed=')) {
          const url = new URL(link.replaceAll('&amp;', '&'), 'https://accreto.tre.systems');
          assert.deepEqual(url.searchParams.getAll('physics'), ['2'], link);
        }
      }
      if (['growth', 'frontiers', 'balance'].includes(page)) {
        assert.ok(html.includes('src="' + root + '/' + page + '.js"'), path);
        assert.ok(readFileSync(path + '.js', 'utf8').includes("fetch('" + root + '/data/'), path);
      }
    }
  }
});

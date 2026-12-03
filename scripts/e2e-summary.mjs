/**
 * Digest the Playwright JSON report into $GITHUB_STEP_SUMMARY: the Actions
 * log viewer is sign-in-gated even on public repos, but the run summary tab
 * renders publicly — so CI failures carry their evidence with them.
 */
import { readFileSync, writeFileSync } from 'node:fs';

const FILE = 'e2e/.artifacts/results.json';

function collectFailures(suites, suitePath, out) {
  for (const suite of suites ?? []) {
    const path = suitePath ? `${suitePath} › ${suite.title}` : (suite.title ?? '');
    for (const spec of suite.specs ?? []) {
      for (const test of spec.tests ?? []) {
        if (test.status === 'expected' || test.status === 'skipped') continue;
        const result = (test.results ?? []).find((r) => r.error) ?? test.results?.[0];
        out.push({
          project: test.projectName ?? '',
          title: `${path} › ${spec.title}`,
          status: test.status,
          message: (result?.error?.message ?? 'no error message recorded').slice(0, 1500),
        });
      }
    }
    collectFailures(suite.suites, path, out);
  }
  return out;
}

let markdown;
try {
  const report = JSON.parse(readFileSync(FILE, 'utf8'));
  const failures = collectFailures(report.suites, '', []);
  const stats = report.stats ?? {};
  markdown = ['# E2E results', '', `- expected: ${stats.expected ?? '?'} · unexpected: ${stats.unexpected ?? '?'} · flaky: ${stats.flaky ?? '?'} · skipped: ${stats.skipped ?? '?'}`, ''];
  if (failures.length === 0) {
    markdown.push('No unexpected test outcomes were recorded (a failure here means the suite itself did not finish — check the artifacts upload).');
  }
  for (const f of failures) {
    markdown.push(`## ✗ ${f.title}`, '', `- project: **${f.project}** · status: **${f.status}**`, '', '```', f.message, '```', '');
  }
} catch {
  markdown = ['# E2E results', '', '`results.json` not found — the suite failed before any test ran. Check the uploaded artifacts and the webServer log step output.'];
}

const summary = process.env.GITHUB_STEP_SUMMARY;
if (summary) {
  writeFileSync(summary, markdown.join('\n') + '\n');
}
console.log(markdown.join('\n'));

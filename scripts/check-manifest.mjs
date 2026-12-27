// Asserts the required package.json fields. Run by scripts/check.node.sh.
// Managed by baseline: no dependencies, reads only the project it is in.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const FUNDING = 'https://github.com/sponsors/PhillipAWells';
const SCOPE = '@pawells/';
const SCRIPTS = ['format:check', 'lint', 'build', 'test'];
const LICENSES = { public: 'MIT', private: 'UNLICENSED' };

const root = fileURLToPath(new URL('..', import.meta.url));
const problems = new Set();
const fail = (file, field) => problems.add(`FAIL: ${file}: ${field}`);
const isObject = (value) => typeof value === 'object' && value !== null && !Array.isArray(value);

function readObject(file) {
  let text;
  try {
    text = readFileSync(join(root, file), 'utf8');
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
    fail(file, 'missing');
    return null;
  }
  try {
    const value = JSON.parse(text);
    if (isObject(value)) return value;
  } catch (error) {
    if (!(error instanceof SyntaxError)) throw error;
  }
  fail(file, 'invalid JSON');
  return null;
}

function checkLicenseAndFunding(file, pkg, config) {
  if (pkg.license !== LICENSES[config.visibility]) fail(file, 'license');
  if (pkg.funding !== FUNDING) fail(file, 'funding');
}

function checkPublishable(file, pkg, config) {
  if (pkg.private === true) return;
  if (typeof pkg.name !== 'string' || !pkg.name.startsWith(SCOPE)) fail(file, 'name');
  checkLicenseAndFunding(file, pkg, config);
  const url = typeof pkg.repository === 'string' ? pkg.repository : pkg.repository?.url;
  const expected = `github.com/${config.repo}`.toLowerCase();
  if (typeof url !== 'string' || !url.toLowerCase().includes(expected)) fail(file, 'repository');
}

const isDirectory = (dir) => statSync(join(root, dir), { throwIfNoEntry: false })?.isDirectory() ?? false;

// Directories matching a workspace pattern of literal and `*` segments.
function expand(pattern) {
  const segments = pattern.split('/').filter((segment) => segment !== '' && segment !== '.');
  if (pattern.startsWith('!') || /[{}?[\]]/.test(pattern) || segments.some((s) => s !== '*' && s.includes('*'))) {
    fail('package.json', `workspaces: unsupported pattern ${pattern}`);
    return [];
  }
  let dirs = [''];
  for (const segment of segments) {
    dirs = dirs.flatMap((dir) => {
      const names = segment !== '*'
        ? [segment]
        : readdirSync(join(root, dir)).filter((name) => !name.startsWith('.') && name !== 'node_modules');
      return names.map((name) => (dir ? `${dir}/${name}` : name)).filter(isDirectory);
    });
  }
  return dirs;
}

function workspaceFiles(pkg) {
  if (pkg.workspaces === undefined) return [];
  const patterns = Array.isArray(pkg.workspaces) ? pkg.workspaces : pkg.workspaces?.packages;
  if (!Array.isArray(patterns) || !patterns.every((pattern) => typeof pattern === 'string')) {
    fail('package.json', 'workspaces');
    return [];
  }
  const dirs = new Set(patterns.flatMap(expand).filter((dir) => dir !== ''));
  return [...dirs]
    .sort()
    .map((dir) => `${dir}/package.json`)
    .filter((file) => existsSync(join(root, file)));
}

function checkRoot(pkg, config) {
  checkLicenseAndFunding('package.json', pkg, config);
  const yarn = typeof pkg.packageManager === 'string' ? /^yarn@(\d+)\./.exec(pkg.packageManager) : null;
  if (!yarn || Number(yarn[1]) < 2) fail('package.json', 'packageManager');
  for (const script of SCRIPTS) {
    if (typeof pkg.scripts?.[script] !== 'string') fail('package.json', `scripts.${script}`);
  }
  checkPublishable('package.json', pkg, config);
}

function check() {
  const config = readObject('.baseline.json');
  if (config) {
    if (!Object.hasOwn(LICENSES, config.visibility)) fail('.baseline.json', 'visibility');
    if (typeof config.repo !== 'string' || !config.repo.includes('/')) fail('.baseline.json', 'repo');
  }
  const pkg = readObject('package.json');
  if (problems.size > 0) return;

  checkRoot(pkg, config);
  for (const file of workspaceFiles(pkg)) {
    const workspace = readObject(file);
    if (workspace) checkPublishable(file, workspace, config);
  }
}

check();
for (const problem of problems) console.error(problem);
process.exitCode = problems.size > 0 ? 1 : 0;

import { parseArgs } from 'node:util';
import { checkLocal, checkPair, failedCheck } from './check.mjs';

const args = process.argv.slice(2);
let mode;
let format = args.some((arg, index) => arg === '--format=json' || (arg === '--format' && args[index + 1] === 'json')) ? 'json' : 'text';
let result;
try {
  const { values } = parseArgs({ args, options: {
    mode: { type: 'string', multiple: true },
    root: { type: 'string', multiple: true },
    peer: { type: 'string', multiple: true },
    format: { type: 'string', multiple: true },
  } });
  mode = values.mode?.[0];
  if (values.format?.length === 1) format = values.format[0];
  for (const [key, argumentsForKey] of Object.entries(values)) {
    if (argumentsForKey.length !== 1 || !argumentsForKey[0].trim()) throw new Error(`Expected one value for --${key}`);
  }
  const root = values.root?.[0] ?? '.';
  const peer = values.peer?.[0];
  if (mode !== 'local' && mode !== 'pair') throw new Error('--mode must be local or pair');
  if (format !== 'text' && format !== 'json') throw new Error('--format must be text or json');
  if (mode === 'local' && peer !== undefined) throw new Error('--peer is only valid in pair mode');
  result = mode === 'pair' ? checkPair({ root, peer }) : checkLocal({ root });
} catch (error) {
  result = failedCheck(mode === 'pair' ? 'pair' : 'local', { code: 'invalid-arguments', message: error.message });
}

if (format === 'json') {
  console.log(JSON.stringify(result, null, 2));
} else {
  const { shared, adapters, pending } = result.counts;
  console.log(`${result.status} (${result.peerChecked ? 'peer checked' : 'peer not checked'}): ${shared} shared, ${adapters} host adapters, ${pending} pending`);
  for (const [role, observed] of Object.entries(result.observed)) {
    console.log(`  ${role}: ${observed.head} (${observed.dirty ? 'managed worktree differs from HEAD' : 'managed worktree matches HEAD'})`);
  }
  for (const { id, reason } of result.classifications.pending) console.log(`  pending [${id}]: ${reason}`);
  for (const issue of result.issues) {
    const location = [issue.role, issue.path ?? issue.entry].filter(Boolean).join(':');
    console.error(`  ${issue.code}${location ? ` [${location}]` : ''}: ${issue.message}`);
  }
}
process.exitCode = result.status === 'failed' ? 1 : 0;

// A line diff of two texts as a unified diff (what DiffText renders), for showing an edit before it is committed.

type Op = { kind: ' ' | '-' | '+'; text: string };

/** The lines of `before` and `after` as kept, removed and added lines (longest common subsequence). */
function operations(before: string[], after: string[]): Op[] {
  const rows = before.length;
  const columns = after.length;
  const width = columns + 1;
  // lcs[i * width + j]: the length of the longest common subsequence of before[i..] and after[j..].
  const lcs = new Uint32Array((rows + 1) * width);
  const at = (i: number, j: number) => lcs[i * width + j] ?? 0;
  for (let i = rows - 1; i >= 0; i--) {
    for (let j = columns - 1; j >= 0; j--) {
      lcs[i * width + j] = before[i] === after[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
    }
  }
  const ops: Op[] = [];
  let i = 0;
  let j = 0;
  while (i < rows || j < columns) {
    const [left, right] = [before[i], after[j]];
    if (left !== undefined && left === right) {
      ops.push({ kind: ' ', text: left });
      i++;
      j++;
    } else if (left !== undefined && (right === undefined || at(i + 1, j) >= at(i, j + 1))) {
      ops.push({ kind: '-', text: left });
      i++;
    } else if (right !== undefined) {
      ops.push({ kind: '+', text: right });
      j++;
    }
  }
  return ops;
}

const lines = (text: string) => (text === '' ? [] : text.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n'));

export type LineDiff = { diff: string; added: number; removed: number };

/** The unified diff of `before` → `after` with `context` unchanged lines around each change (empty: no change). */
export function lineDiff(before: string, after: string, context = 3): LineDiff {
  const ops = operations(lines(before), lines(after));
  const added = ops.filter((op) => op.kind === '+').length;
  const removed = ops.filter((op) => op.kind === '-').length;
  if (added + removed === 0) return { diff: '', added, removed };

  // Which lines are shown: every change and `context` lines around it.
  const shown = new Set<number>();
  ops.forEach((op, index) => {
    if (op.kind === ' ') return;
    for (let k = Math.max(0, index - context); k <= Math.min(ops.length - 1, index + context); k++) shown.add(k);
  });

  // One hunk per run of shown lines, with the line numbers it starts at on both sides.
  type Hunk = { oldStart: number; newStart: number; oldCount: number; newCount: number; body: string[] };
  const hunks: Hunk[] = [];
  let current: Hunk | null = null;
  let oldLine = 1;
  let newLine = 1;
  ops.forEach((op, index) => {
    if (shown.has(index)) {
      if (!current) {
        current = { oldStart: oldLine, newStart: newLine, oldCount: 0, newCount: 0, body: [] };
        hunks.push(current);
      }
      current.body.push(op.kind + op.text);
      if (op.kind !== '+') current.oldCount++;
      if (op.kind !== '-') current.newCount++;
    } else {
      current = null;
    }
    if (op.kind !== '+') oldLine++;
    if (op.kind !== '-') newLine++;
  });

  const diff = hunks
    .flatMap((h) => [`@@ -${h.oldStart},${h.oldCount} +${h.newStart},${h.newCount} @@`, ...h.body])
    .join('\n');
  return { diff: diff + '\n', added, removed };
}

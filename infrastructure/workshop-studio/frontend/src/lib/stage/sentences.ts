/** Short words that end in a full stop without ending the sentence. */
const ABBREVIATIONS = new Set(['bv', 'bijv', 'nl', 'o.a', 'm.a.w', 'd.w.z', 'enz', 'ca', 'nr', 'max', 'min', 'incl', 'excl', 'resp', 'vb', 'art', 'dhr', 'mevr', 'dr', 'mr', 'ing', 'st'])

/**
 * A text as the sentences the audience screen shows one at a time. A `[[term]]` is never cut, an abbreviation or an
 * initial does not end a sentence, and what follows a colon stays with it. Text without a sentence end comes back whole.
 */
export function splitSentences(text: string): string[] {
  const src = text.replace(/\s+/g, ' ').trim()
  if (!src) return []
  const out: string[] = []
  let start = 0
  let depth = 0
  for (let i = 0; i < src.length; i += 1) {
    const two = src.slice(i, i + 2)
    if (two === '[[') depth += 1
    else if (two === ']]') depth = Math.max(0, depth - 1)
    if (depth > 0) continue
    const c = src[i]
    if (c !== '.' && c !== '!' && c !== '?' && c !== '…') continue
    // closing quotes and brackets belong to the sentence they close
    let end = i + 1
    while (end < src.length && /["”’')\]]/.test(src[end]!)) end += 1
    if (end >= src.length) break
    if (src[end] !== ' ') continue
    const next = src[end + 1] ?? ''
    // a new sentence starts with a capital, a digit, a quote or a term
    if (!/[A-ZÀ-Þ0-9"“‘'([]/.test(next)) continue
    if (c === '.') {
      const word = /([A-Za-zÀ-ÿ.]+)$/.exec(src.slice(start, i))?.[1] ?? ''
      if (word.length === 1 || ABBREVIATIONS.has(word.toLowerCase())) continue
      // "14. November" and "v1.0. Daarna" stay rare enough to leave alone; a number list "1. 2." is not prose
    }
    out.push(src.slice(start, end).trim())
    start = end + 1
    i = end
  }
  const rest = src.slice(start).trim()
  if (rest) out.push(rest)
  return out
}

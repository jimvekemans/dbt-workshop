/**
 * A filter box entry as a test over the text fields of a row.
 *
 * Terms are separated by spaces and all must match (in any field). A term matches anywhere in a field, case-insensitive;
 * `*` stands for any text and `?` for exactly one character, so `INTEL-12*` and `*-12??` work without anchors.
 * An empty entry matches everything.
 */
export function matcher(query: string): (fields: string[]) => boolean {
  const terms = query.trim().split(/\s+/).filter(Boolean);
  const patterns = terms.map((term) => {
    const source = [...term].map((c) => (c === '*' ? '.*' : c === '?' ? '.' : c.replace(/[.+^${}()|[\]\\]/g, '\\$&'))).join('');
    return new RegExp(source, 'i');
  });
  return (fields) => patterns.every((p) => fields.some((f) => p.test(f)));
}

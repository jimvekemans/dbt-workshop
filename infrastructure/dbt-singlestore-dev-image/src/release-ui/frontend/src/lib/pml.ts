/** What the hub accepts as a PML script name (`pml_changes` in vdp-vaultspeed-release): `[A-Za-z0-9_.-]+.sql`, no leading dot. */
export function pmlNameProblem(name: string): string | null {
  if (!name) return 'Geef een naam op.';
  if (name.startsWith('.')) return `"${name}" mag niet met een punt beginnen.`;
  if (!/^[A-Za-z0-9_.-]+$/.test(name)) return `"${name}" mag enkel letters, cijfers en _ - . bevatten.`;
  if (!name.toLowerCase().endsWith('.sql')) return `"${name}" moet op .sql eindigen.`;
  return null;
}

/** A file name from the PC as a PML script name: directories dropped, other characters become `_`. */
export const pmlNameOf = (fileName: string) => (fileName.split(/[\\/]/).pop() ?? fileName).trim().replace(/[^A-Za-z0-9_.-]/g, '_');

/** The request body of the hub is capped at 1 MiB: stay below it, with the rest of the request in mind. */
export const MAX_SCRIPT_BYTES = 800 * 1024;
export const MAX_PML_BYTES = 900 * 1024;

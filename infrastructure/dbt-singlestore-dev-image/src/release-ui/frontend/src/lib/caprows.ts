/**
 * Caps a scroll container at the height of the first `rows` body rows of the table inside it (the header included);
 * the other rows are reached by scrolling. `null` lifts the cap. Rows differ in height (a zip with five tickets), so
 * the height is measured, and measured again when rows come, go or resize.
 *
 * Use on the element around the table: `<div class="table-scroll" use:capRows={25}>`.
 */
export function capRows(node: HTMLElement, rows: number | null) {
  let limit = rows;

  const apply = () => {
    const body = node.querySelectorAll<HTMLTableRowElement>('tbody > tr');
    const beyond = limit === null ? undefined : body[limit];
    node.classList.toggle('capped', !!beyond);
    if (!beyond) {
      node.style.maxHeight = '';
      return;
    }
    const top = node.getBoundingClientRect().top - node.scrollTop;
    node.style.maxHeight = `${Math.ceil(beyond.getBoundingClientRect().top - top)}px`;
  };

  const mutations = new MutationObserver(apply);
  mutations.observe(node, { childList: true, subtree: true, characterData: true });
  const sizes = new ResizeObserver(apply);
  sizes.observe(node);
  apply();

  return {
    update(next: number | null) {
      limit = next;
      apply();
    },
    destroy() {
      mutations.disconnect();
      sizes.disconnect();
    },
  };
}

/** The number of rows a list of zips or branches shows before it scrolls. */
export const ROW_CAP = 25;

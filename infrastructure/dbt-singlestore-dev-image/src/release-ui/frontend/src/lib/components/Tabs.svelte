<script lang="ts">
  let {
    tabs,
    active = $bindable(),
    label,
  }: {
    tabs: { id: string; label: string }[];
    /** The id of the selected tab. The page renders `<div id="panel-<id>" role="tabpanel">` itself. */
    active: string;
    label: string;
  } = $props();

  let buttons = $state<Record<string, HTMLButtonElement>>({});

  function select(id: string, focus = false) {
    active = id;
    if (focus) buttons[id]?.focus();
  }

  function onkeydown(event: KeyboardEvent, index: number) {
    const last = tabs.length - 1;
    const target =
      event.key === 'ArrowRight'
        ? index === last
          ? 0
          : index + 1
        : event.key === 'ArrowLeft'
          ? index === 0
            ? last
            : index - 1
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? last
              : null;
    if (target === null) return;
    event.preventDefault();
    const next = tabs[target];
    if (next) select(next.id, true);
  }
</script>

<div class="row tablist" role="tablist" aria-label={label}>
  {#each tabs as tab, i (tab.id)}
    <button
      type="button"
      role="tab"
      id="tab-{tab.id}"
      class="small"
      class:primary={active === tab.id}
      aria-selected={active === tab.id}
      aria-controls="panel-{tab.id}"
      tabindex={active === tab.id ? 0 : -1}
      bind:this={buttons[tab.id]}
      onclick={() => select(tab.id)}
      onkeydown={(e) => onkeydown(e, i)}
    >{tab.label}</button>
  {/each}
</div>

<script lang="ts">
  // Under analysis from a chat link (a bot's analysis, botdesk's) whose run
  // went on when it was fetched: says the lines are preliminary and when
  // newer ones are expected. The file is fetched again each time the game
  // or source is shown, and when its next copy is due while it's shown;
  // the backend paces both (`analysis_link.rs`). Check now fetches at once.
  import { linkNoteText } from './analysis';
  import { api, errorMessage } from './api';
  import type { AnalysisLinkStatus } from './bindings/AnalysisLinkStatus';
  import type { SessionView } from './bindings/SessionView';
  import { clock } from './clock.svelte';

  let { view }: { view: SessionView } = $props();

  let status = $state<AnalysisLinkStatus | null>(null);
  let checking = $state(false);
  let failed = $state<string | null>(null);
  let now = $state(Date.now() / 1000);

  /** The game and source shown; a change is the game shown again. */
  const key = $derived(
    view.analysisOpen && view.dbId != null && view.shownSource != null ? `${view.dbId}|${view.shownSource}` : '',
  );

  let generation = 0;

  async function refresh(asked: boolean) {
    const mine = generation;
    checking = true;
    failed = null;
    try {
      const s = await api.refreshAnalysisLink(asked);
      if (mine === generation) status = s;
    } catch (e) {
      if (mine === generation) failed = errorMessage(e);
    } finally {
      if (mine === generation) checking = false;
    }
  }

  $effect(() => {
    const k = key;
    generation++;
    status = null;
    checking = false;
    failed = null;
    if (!k) return;
    const mine = generation;
    void api
      .analysisLinkStatus()
      .then((s) => {
        if (mine !== generation) return;
        status = s;
        if (s) void refresh(false);
      })
      .catch(() => {});
  });

  // When the next copy is due while shown, fetch it.
  $effect(() => {
    const due = status?.dueAt;
    if (due == null) return;
    const wait = Math.max(0, due * 1000 - Date.now()) + 1000;
    const timer = setTimeout(() => void refresh(false), Math.min(wait, 6 * 3600 * 1000));
    return () => clearTimeout(timer);
  });

  // The note's wording turns with the clock.
  $effect(() => {
    if (!status) return;
    now = Date.now() / 1000;
    const timer = setInterval(() => (now = Date.now() / 1000), 20000);
    return () => clearInterval(timer);
  });

  const time = (unix: number) =>
    new Date(unix * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit', ...clock.options });
</script>

{#if status}
  <p class="link-note" role="status">
    <span>{linkNoteText(status, now, time)}</span>
    {#if checking}
      <span class="checking">Checking…</span>
    {:else}
      <button class="small" title="Fetch the analysis again from {status.file}" onclick={() => refresh(true)}
        >Check now</button
      >
    {/if}
    {#if failed}<span class="failed">{failed}</span>{/if}
  </p>
{/if}

<style>
  .link-note {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 8px;
  }
  .small {
    font-size: 12px;
    padding: 1px 8px;
    white-space: nowrap;
  }
  .failed {
    color: var(--warn);
  }
</style>

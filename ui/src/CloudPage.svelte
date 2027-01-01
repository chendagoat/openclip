<script lang="ts">
  /** What extensions are planned for. Nothing here can be used yet, and the page says so. */
  const planned = [
    ["Free up space", "Move older clips to your own cloud storage, and still find them here."],
    ["Back up", "Keep a second copy of your clips, in case something happens to this computer."],
    ["Share a link", "Send a clip that is too large for Discord."],
  ];
</script>

<header class="settle">
  <h1>Cloud</h1>
  <p class="muted">Your recordings are only on this computer.</p>
</header>

<section class="group settle" style:--i={1}>
  <h2>Extensions</h2>
  <div>
    <p class="none">There are none yet.</p>
    <p class="muted">
      They'll connect openclip to storage you already have, such as Google Drive, and each stays off until you
      turn it on.
    </p>
  </div>
</section>

<section class="group settle" style:--i={2}>
  <h2>Planned</h2>
  <ul>
    {#each planned as [name, what] (name)}
      <li>
        <strong>{name}</strong>
        <span class="muted">{what}</span>
      </li>
    {/each}
  </ul>
</section>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 16px;
    margin-bottom: 32px;
  }
  h1 {
    font-size: 30px;
    line-height: 1.2;
  }
  .none {
    padding-top: 9px;
    font-weight: 550;
  }
  p.muted {
    max-width: 58ch;
  }
  section p.muted {
    margin-top: 4px;
    font-size: 13px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: 176px minmax(0, 1fr);
    gap: 4px 24px;
    padding: 14px 0;
  }
  li:first-child {
    padding-top: 10px;
  }
  li + li {
    border-top: 1px solid var(--hairline);
  }
  strong {
    font-weight: 550;
  }
  li .muted {
    font-size: 13px;
    line-height: 1.7;
  }
  @media (max-width: 960px) {
    li {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>

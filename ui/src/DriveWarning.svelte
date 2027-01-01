<script lang="ts">
  import Ask from "./Ask.svelte";

  interface Props {
    strong: string;
    text: string;
    /** Closed, in whatever way. */
    onread: () => void;
    onlargest: () => void;
  }
  let { strong, text, onread, onlargest }: Props = $props();
</script>

<Ask label={strong} onlater={onread}>
  <h2>{strong.replace(/\.$/, "")}</h2>
  <p>{text}</p>
  <p class="muted">This comes once, and again only after there was more space. Settings has the switch.</p>
  <div class="answers">
    <button class="button main" onclick={onlargest}>Show the largest</button>
    <button class="button quiet" onclick={onread}>Got it</button>
  </div>
</Ask>

<style>
  h2 {
    margin-bottom: 8px;
    font-size: 22px;
    line-height: 1.3;
  }
  .muted {
    margin-top: 8px;
    font-size: 13px;
  }
  .answers {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 16px;
  }
</style>

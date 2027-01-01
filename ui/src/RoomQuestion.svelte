<script lang="ts">
  import { api } from "./api";
  import Ask from "./Ask.svelte";
  import Confirm from "./Confirm.svelte";

  // Asked before a storage limit deletes anything for the first time.
  interface Props {
    /** Which limit is exceeded, and what a yes does. */
    over: string;
    effect: string;
    /** The limits it is about. */
    storage: boolean;
    highlights: boolean;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    /** Closed without a yes. */
    onlater: () => void;
    /** The player would rather have another limit. */
    onlimit: () => void;
  }
  let { over, effect, storage, highlights, attempt, onlater, onlimit }: Props = $props();
  const question = "Make room by deleting the oldest?";
</script>

<Ask label={question} {onlater}>
  <p class="over">{over} openclip deletes none of them until you say so.</p>
  <Confirm
    {question}
    {effect}
    keep="Not now"
    go="Delete the oldest"
    onkeep={onlater}
    ongo={() => attempt(() => api.makeRoom(storage, highlights))}
  />
  <button class="button quiet" onclick={onlimit}>Change the limit</button>
</Ask>

<style>
  .over {
    margin-bottom: 12px;
  }
  .button {
    min-height: 36px;
    margin-top: 8px;
  }
</style>

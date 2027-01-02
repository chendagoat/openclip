<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Recording } from "./api";
  import Confirm from "./Confirm.svelte";
  import { deleteEffect, type Found } from "./copies";
  import { displayTitle, size } from "./format";

  interface Props {
    recording: Recording;
    /** An extension is on, so there may be a copy. */
    extension: boolean;
    onkeep: () => void;
    ongo: () => unknown;
  }
  let { recording: r, extension, onkeep, ongo }: Props = $props();

  let looked = $state<Found>();
  const found = $derived(extension ? looked : "off");
  // What was noted down earlier isn't enough here: the copy may be gone by now.
  onMount(async () => {
    if (extension) looked = await api.lookUp(r.id).catch(() => "unsure" as const);
  });
</script>

<Confirm
  question={`Delete “${displayTitle(r.title, new Date(r.created_at))}”?`}
  effect={deleteEffect(size(r.size_bytes), found)}
  keep="Keep it"
  go="Delete for good"
  waiting={!found}
  {onkeep}
  {ongo}
/>

<script lang="ts">
  interface Props {
    on: boolean;
    /** What it is the star of. */
    name: string;
    /** The key that does the same. */
    key: string;
    onclick: () => void;
  }
  let { on, name, key, onclick }: Props = $props();
</script>

<button
  type="button"
  class={{ on }}
  aria-pressed={on}
  aria-label={`Favorite, ${name}`}
  title={`Favorites are never deleted to make room. Or press ${key}`}
  {onclick}
>
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path
      d="M10 2.6l2.2 4.7 5.1.6-3.8 3.5 1 5.1L10 14l-4.5 2.5 1-5.1L2.7 7.9l5.1-.6z"
      stroke-width="1.5"
      stroke-linejoin="round"
    />
  </svg>
</button>

<style>
  button {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    background: none;
    border: 0;
    border-radius: 8px;
    color: var(--muted);
    cursor: pointer;
    transition:
      color 200ms var(--settle),
      transform 200ms var(--settle),
      outline-color 250ms var(--settle),
      outline-offset 250ms var(--settle);
  }
  path {
    fill: transparent;
    stroke: currentColor;
    transition: fill 250ms var(--settle);
  }
  button:hover {
    color: var(--amber);
  }
  button:active {
    transform: scale(0.98);
  }
  .on {
    color: var(--amber);
  }
  .on path {
    fill: currentColor;
  }
</style>

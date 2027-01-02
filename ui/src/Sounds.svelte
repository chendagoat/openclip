<script lang="ts">
  import { onMount } from "svelte";
  import type { Levels } from "./api";

  // Plays the game and the microphone next to a silent video, because a browser can only play one
  // sound track of a video, and not change how loud a part of it is.
  interface Props {
    video: HTMLVideoElement;
    /** Where the two sounds are, without the last part. */
    url: string;
    levels: Levels;
    onfail: () => void;
  }
  let { video, url, levels, onfail }: Props = $props();
  let game: HTMLAudioElement;
  let microphone: HTMLAudioElement;
  const both = () => [game, microphone];
  let ready = $state(false);

  $effect(() => {
    game.volume = levels.game;
    microphone.volume = levels.microphone;
    // Until they can play, the video is heard, and that at least gets quieter.
    if (!ready) video.volume = Math.max(levels.game, levels.microphone);
  });

  onMount(() => {
    function follow(apart: number) {
      if (!ready) return;
      for (const sound of both()) {
        if (video.currentTime >= sound.duration - 0.05) continue; // playing on would start it over
        if (Math.abs(sound.currentTime - video.currentTime) > apart) sound.currentTime = video.currentTime;
        if (video.paused || video.seeking) sound.pause();
        else if (sound.paused) sound.play().catch(() => {});
      }
    }
    function begin() {
      if (ready || both().some((sound) => sound.readyState < 3)) return;
      ready = true;
      follow(0);
      video.muted = true; // until now it was heard as it was recorded
    }
    function pace() {
      // Loading goes back to the default one.
      for (const sound of both()) sound.defaultPlaybackRate = sound.playbackRate = video.playbackRate;
    }
    pace();
    const sounds = both();
    const stop = new AbortController();
    const on = (target: HTMLMediaElement, names: string[], run: () => void) =>
      names.forEach((name) => target.addEventListener(name, run, { signal: stop.signal }));
    on(video, ["play", "playing", "seeked"], () => follow(0.02));
    on(video, ["pause", "seeking", "waiting", "ended"], () => ready && both().forEach((s) => s.pause()));
    on(video, ["ratechange"], pace);
    on(video, ["timeupdate"], () => follow(0.08)); // about four times a second
    both().forEach((sound) => on(sound, ["canplay"], begin));
    both().forEach((sound) => on(sound, ["error"], onfail));
    begin();
    return () => {
      stop.abort();
      video.muted = false;
      for (const sound of sounds) {
        sound.removeAttribute("src");
        sound.load();
      }
    };
  });
</script>

<audio bind:this={game} src={`${url}/game`} preload="auto"></audio>
<audio bind:this={microphone} src={`${url}/microphone`} preload="auto"></audio>

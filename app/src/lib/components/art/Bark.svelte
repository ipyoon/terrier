<!-- The ScottyLabs dog barking code symbols. They spring out of its mouth, settle, and move
     out of the pointer's way. Decorative, so it is hidden from assistive technology. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import dog from "$lib/assets/scottylabs-dog-only.svg";
  import { advance, atRest, glyphs, loaded, placement, settled, type Point } from "./bark";

  let { letters = "" }: {
    /** Up to three characters barked in place of the symbols nearest the mouth. */
    letters?: string;
  } = $props();

  const id = $props.id();

  let bodies = $state.raw(atRest());
  let barks = $state(0);
  let drawing: SVGSVGElement | undefined = $state();
  let pointer: Point | null = null;
  let frame = 0;
  let previous = 0;

  function tick(time: number) {
    // A slow frame must not let the springs overshoot and fly apart.
    const seconds = Math.min((time - previous) / 1000, 1 / 30);
    previous = time;

    const next = bodies.map((body, index) => advance(body, glyphs[index], pointer, seconds));
    const still = seconds > 0 && next.every((body, index) => settled(bodies[index], body));
    bodies = next;
    frame = still ? 0 : requestAnimationFrame(tick);
  }

  function wake() {
    if (frame !== 0 || prefersReducedMotion.current) return;
    previous = performance.now();
    frame = requestAnimationFrame(tick);
  }

  function bark() {
    if (prefersReducedMotion.current) return;
    bodies = loaded();
    barks += 1;
    wake();
  }

  function follow(event: PointerEvent) {
    const toDrawing = drawing?.getScreenCTM()?.inverse();
    pointer = toDrawing ? new DOMPoint(event.clientX, event.clientY).matrixTransform(toDrawing) : null;
    wake();
  }

  function release() {
    pointer = null;
    wake();
  }

  onMount(() => {
    bark();

    return () => cancelAnimationFrame(frame);
  });
</script>

<svg
  bind:this={drawing}
  viewBox="92 24 968 704"
  aria-hidden="true"
  onpointermove={follow}
  onpointerleave={release}
  onpointerdown={bark}
>
  <defs>
    <!-- The same gradient as the dog, so a symbol changes color as it crosses it. -->
    <linearGradient id="{id}-brand" x1="232" y1="175" x2="784" y2="700" gradientUnits="userSpaceOnUse">
      <stop offset="0.1" style:stop-color="var(--brand-cyan)" />
      <stop offset="0.42" style:stop-color="var(--brand-blue)" />
      <stop offset="0.86" style:stop-color="var(--brand-red)" />
    </linearGradient>
    <linearGradient id="{id}-fade" x1="0" y1="610" x2="0" y2="728" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="white" />
      <stop offset="1" stop-color="white" stop-opacity="0.12" />
    </linearGradient>
    <mask id="{id}-ground" maskUnits="userSpaceOnUse" x="92" y="24" width="968" height="704">
      <rect x="92" y="24" width="968" height="704" fill="url(#{id}-fade)" />
    </mask>
    <mask id="{id}-symbols" maskUnits="userSpaceOnUse" x="92" y="24" width="968" height="704">
      {#each glyphs as glyph, index (index)}
        {#if letters[index]}
          <text transform={placement(bodies[index], { ...glyph, turn: 0 })} dy="0.35em">{letters[index]}</text>
        {:else}
          <path d={glyph.shape} transform={placement(bodies[index], glyph)} />
        {/if}
      {/each}
    </mask>
  </defs>

  <g mask="url(#{id}-ground)">
    {#key barks}
      <image class="dog" href={dog} x="100" y="272" width="494" height="455" />
    {/key}
    <rect x="92" y="24" width="968" height="704" fill="url(#{id}-brand)" mask="url(#{id}-symbols)" />
  </g>
</svg>

<style>
  svg {
    display: block;
    width: 100%;
    height: auto;
    touch-action: pan-y;
  }

  path {
    fill: none;
    stroke: white;
    stroke-width: 22;
  }

  text {
    fill: white;
    font: 700 168px var(--font-heading);
    text-anchor: middle;
  }

  .dog {
    transform-box: fill-box;
    transform-origin: 30% 100%;
  }

  /* The dog leans back into each bark. */
  @media (prefers-reduced-motion: no-preference) {
    .dog {
      animation: recoil 0.5s cubic-bezier(0.2, 0.8, 0.3, 1);
    }
  }

  @keyframes recoil {
    0% {
      transform: rotate(0);
    }
    22% {
      transform: rotate(-3.5deg) scaleY(1.02);
    }
    100% {
      transform: rotate(0);
    }
  }
</style>

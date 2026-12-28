<script lang="ts">
  import { artUrl, getBestCachedArtUrl } from './api';

  let {
    artId,
    alt = '',
  }: {
    artId: number;
    alt?: string;
  } = $props();

  const cachedSrc = $derived(getBestCachedArtUrl(artId));
  const largeSrc = $derived(artUrl(artId, 'large', false));
  let largeLoaded = $state(false);
  let lastArtId = $state<number | null>(null);

  $effect(() => {
    if (lastArtId !== artId) {
      lastArtId = artId;
      largeLoaded = cachedSrc === largeSrc;
    }
  });
</script>

{#if cachedSrc && cachedSrc !== largeSrc}
  <img class="prog-art base" src={cachedSrc} {alt} decoding="sync" />
{/if}
{#if largeSrc}
  <img
    class="prog-art full"
    class:ready={largeLoaded || !cachedSrc || cachedSrc === largeSrc}
    src={largeSrc}
    {alt}
    onload={() => (largeLoaded = true)}
  />
{/if}

<style>
  .prog-art {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    border-radius: inherit;
  }
  .prog-art.full {
    opacity: 0;
    transition: opacity 180ms ease;
  }
  .prog-art.full.ready {
    opacity: 1;
  }
</style>

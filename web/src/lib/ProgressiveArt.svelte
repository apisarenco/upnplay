<script lang="ts">
  import { artUrl, getBestCachedArtUrl } from './api';
  import Icon, { type IconName } from './Icon.svelte';

  let {
    artId,
    alt = '',
    fallbackIcon = 'music',
  }: {
    artId: number;
    alt?: string;
    fallbackIcon?: IconName;
  } = $props();

  const cachedSrc = $derived(getBestCachedArtUrl(artId));
  const largeSrc = $derived(artUrl(artId, 'large', false));
  let largeLoaded = $state(false);
  let baseFailed = $state(false);
  let largeFailed = $state(false);
  let lastArtId = $state<number | null>(null);

  $effect(() => {
    if (lastArtId !== artId) {
      lastArtId = artId;
      largeLoaded = cachedSrc === largeSrc;
      baseFailed = false;
      largeFailed = false;
    }
  });
</script>

{#if largeFailed && (!cachedSrc || cachedSrc === largeSrc || baseFailed)}
  <div class="art-ph"><Icon name={fallbackIcon} size={28} /></div>
{:else}
  {#if cachedSrc && cachedSrc !== largeSrc && !baseFailed}
    <img
      class="prog-art base"
      src={cachedSrc}
      {alt}
      decoding="sync"
      onerror={() => (baseFailed = true)}
    />
  {/if}
  {#if largeSrc && !largeFailed}
    <img
      class="prog-art full"
      class:ready={largeLoaded || !cachedSrc || cachedSrc === largeSrc || baseFailed}
      src={largeSrc}
      {alt}
      onload={() => (largeLoaded = true)}
      onerror={() => (largeFailed = true)}
    />
  {/if}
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
  .art-ph {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }
</style>

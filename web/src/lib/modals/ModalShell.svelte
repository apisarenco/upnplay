<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

  let {
    title,
    wide = false,
    extraClass = '',
    isDirty = false,
    disableClose = false,
    asForm = false,
    onClose,
    onSubmit = null,
    subtitle = null,
    children,
  }: {
    title: string;
    wide?: boolean;
    extraClass?: string;
    isDirty?: boolean;
    disableClose?: boolean;
    asForm?: boolean;
    onClose: () => void;
    onSubmit?: ((e: SubmitEvent) => void) | null;
    subtitle?: Snippet | null;
    children: Snippet;
  } = $props();

  let backdropDownTarget: EventTarget | null = null;

  function onPointerDown(e: PointerEvent) {
    backdropDownTarget = e.target;
  }

  function onBackdropClick(e: MouseEvent) {
    const startedOnBackdrop = backdropDownTarget === e.currentTarget;
    backdropDownTarget = null;
    if (!startedOnBackdrop || e.target !== e.currentTarget) return;
    if (isDirty || disableClose) return;
    onClose();
  }
</script>

<div class="modal-backdrop" onpointerdown={onPointerDown} onclick={onBackdropClick}>
  {#if asForm}
    <form
      class={`modal ${wide ? 'wide' : ''} ${extraClass}`.trim()}
      role="dialog"
      aria-modal="true"
      onclick={(e) => e.stopPropagation()}
      onsubmit={(e) => onSubmit?.(e)}
    >
      <div class="modal-header">
        <div>
          <h3>{title}</h3>
          {#if subtitle}
            <div class="modal-sub">{@render subtitle()}</div>
          {/if}
        </div>
        <button
          type="button"
          class="circle-btn sm"
          aria-label="Close"
          disabled={disableClose}
          onclick={onClose}
        >
          <Icon name="close" size={15} />
        </button>
      </div>
      {@render children()}
    </form>
  {:else}
    <div
      class={`modal ${wide ? 'wide' : ''} ${extraClass}`.trim()}
      role="dialog"
      aria-modal="true"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="modal-header">
        <div>
          <h3>{title}</h3>
          {#if subtitle}
            <div class="modal-sub">{@render subtitle()}</div>
          {/if}
        </div>
        <button
          type="button"
          class="circle-btn sm"
          aria-label="Close"
          disabled={disableClose}
          onclick={onClose}
        >
          <Icon name="close" size={15} />
        </button>
      </div>
      {@render children()}
    </div>
  {/if}
</div>

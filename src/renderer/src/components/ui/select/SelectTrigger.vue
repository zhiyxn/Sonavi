<script setup lang="ts">
import type { HTMLAttributes } from "vue"
import { ChevronDown } from '@lucide/vue'
import { SelectIcon, SelectTrigger } from "reka-ui"
import { cn } from "@/lib/utils"

const props = withDefaults(
  defineProps<{ class?: HTMLAttributes["class"], size?: "sm" | "default" }>(),
  { class: undefined, size: "default" },
)
</script>

<template>
  <SelectTrigger
    data-slot="select-trigger"
    :data-size="size"
    :class="cn(
      `border-input data-[placeholder]:text-muted-foreground [&_svg:not([class*='text-'])]:text-muted-foreground focus-visible:border-ring focus-visible:ring-ring/25 aria-invalid:ring-destructive/20 aria-invalid:border-destructive flex w-fit items-center justify-between gap-2 rounded-[var(--sonavi-control-radius)] border bg-[var(--sonavi-canvas)] px-3 py-2 text-[13px] whitespace-nowrap shadow-[var(--sonavi-shadow-xs)] transition-[border-color,box-shadow,background-color] outline-none hover:border-[var(--sonavi-border-strong)] focus-visible:ring-3 disabled:cursor-not-allowed disabled:opacity-50 data-[size=default]:h-9 data-[size=sm]:h-8 *:data-[slot=select-value]:line-clamp-1 *:data-[slot=select-value]:flex *:data-[slot=select-value]:items-center *:data-[slot=select-value]:gap-2 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4`,
      props.class,
    )"
  >
    <slot />
    <SelectIcon as-child>
      <ChevronDown class="size-4 opacity-55" />
    </SelectIcon>
  </SelectTrigger>
</template>

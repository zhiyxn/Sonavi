import { cva, type VariantProps } from 'class-variance-authority'

export const buttonVariants = cva(
  'inline-flex shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-[var(--sonavi-control-radius)] text-[13px] font-medium tracking-[-0.005em] transition-all duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--sonavi-accent)] disabled:pointer-events-none disabled:opacity-45',
  {
    variants: {
      variant: {
        default:
          'bg-[var(--sonavi-accent)] text-white shadow-[var(--sonavi-shadow-xs)] hover:bg-[var(--sonavi-accent-hover)] active:scale-[0.98]',
        outline:
          'border border-[var(--sonavi-border)] bg-[var(--sonavi-raised)] text-[var(--sonavi-ink)] shadow-[var(--sonavi-shadow-xs)] hover:border-[var(--sonavi-border-strong)] hover:bg-[var(--sonavi-subtle)] active:scale-[0.98]',
        ghost:
          'text-[var(--sonavi-text-secondary)] hover:bg-[var(--sonavi-hover-surface)] hover:text-[var(--sonavi-ink)]'
      },
      size: {
        default: 'h-9 px-3.5 py-2',
        sm: 'h-8 px-2.5 text-xs',
        lg: 'h-10 px-5',
        icon: 'size-9',
        'icon-sm': 'size-8'
      }
    },
    defaultVariants: {
      variant: 'default',
      size: 'default'
    }
  }
)

export type ButtonVariants = VariantProps<typeof buttonVariants>

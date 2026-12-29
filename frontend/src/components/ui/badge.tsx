import * as React from 'react'
import { cva, type VariantProps } from 'class-variance-authority'
import { cn } from '@/lib/utils'

const badgeVariants = cva(
  'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium transition-colors whitespace-nowrap',
  {
    variants: {
      variant: {
        default: 'border-border bg-badge-default-surface text-badge-default-foreground',
        success: 'border-success-border bg-success-surface text-success-foreground',
        info: 'border-info-border bg-info-surface text-info-foreground',
        warning: 'border-warning-border bg-warning-surface text-warning-foreground',
        danger: 'border-danger-border bg-danger-surface text-danger-foreground',
        outline: 'border-border-strong bg-transparent text-muted-foreground',
      },
    },
    defaultVariants: {
      variant: 'default',
    },
  },
)

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>, VariantProps<typeof badgeVariants> {}

export function Badge({ className, variant, ...props }: BadgeProps) {
  return <span className={cn(badgeVariants({ variant }), className)} {...props} />
}

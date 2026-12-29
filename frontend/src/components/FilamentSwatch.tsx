import { cn } from '@/lib/utils'

interface FilamentSwatchProps {
  colorHex: string | null | undefined
  size?: 'sm' | 'md'
  title?: string
  className?: string
}

const SIZE_CLASSES: Record<NonNullable<FilamentSwatchProps['size']>, string> = {
  sm: 'h-2.5 w-2.5',
  md: 'h-3 w-3',
}

export function FilamentSwatch({ colorHex, size = 'md', title, className }: FilamentSwatchProps) {
  return (
    <span
      title={title}
      aria-hidden={title ? undefined : true}
      className={cn(
        'filament-swatch inline-block shrink-0 rounded-full border border-swatch-border',
        SIZE_CLASSES[size],
        className,
      )}
      style={{ backgroundColor: colorHex ?? '#52525b' }}
    />
  )
}

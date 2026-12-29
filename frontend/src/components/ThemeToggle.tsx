import { useState } from 'react'
import * as Popover from '@radix-ui/react-popover'
import { Check, Monitor, Moon, Sun } from 'lucide-react'
import type { ResolvedTheme, ThemePreference } from '@/lib/theme'
import { cn } from '@/lib/utils'
import { Button } from './ui/button'

interface ThemeToggleProps {
  preference: ThemePreference
  systemTheme: ResolvedTheme
  onChange: (next: ThemePreference) => void
}

const THEME_OPTIONS: {
  value: ThemePreference
  label: string
  Icon: typeof Sun
}[] = [
  { value: 'light', label: 'Light', Icon: Sun },
  { value: 'dark', label: 'Dark', Icon: Moon },
  { value: 'system', label: 'System', Icon: Monitor },
]

export function ThemeToggle({ preference, systemTheme, onChange }: ThemeToggleProps) {
  const [open, setOpen] = useState(false)

  const TriggerIcon = preference === 'light' ? Sun : preference === 'dark' ? Moon : Monitor
  const label =
    preference === 'light'
      ? 'Theme: Light'
      : preference === 'dark'
        ? 'Theme: Dark'
        : `Theme: System (${systemTheme})`

  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-8 w-8"
          aria-label={label}
          title={label}
        >
          <TriggerIcon className="h-4 w-4" />
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={8}
          className="z-50 w-52 rounded-xl border border-border bg-popover p-1.5 text-foreground shadow-xl focus:outline-none"
        >
          <div role="radiogroup" aria-label="Color theme" className="space-y-0.5">
            {THEME_OPTIONS.map(({ value, label: optionLabel, Icon }) => {
              const selected = preference === value
              return (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  onClick={() => {
                    onChange(value)
                    setOpen(false)
                  }}
                  className={cn(
                    'flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs transition-colors cursor-pointer',
                    selected
                      ? 'bg-secondary font-medium text-foreground'
                      : 'text-secondary-foreground hover:bg-secondary/60 hover:text-foreground',
                  )}
                >
                  <span className="flex items-center gap-2.5 min-w-0">
                    <Icon className="h-4 w-4 shrink-0 text-muted-foreground" />
                    <span className="min-w-0">
                      <span className="block leading-tight">{optionLabel}</span>
                      {value === 'system' && (
                        <span className="mt-0.5 block text-[11px] font-normal text-muted-foreground">
                          Currently {systemTheme}
                        </span>
                      )}
                    </span>
                  </span>
                  {selected && <Check className="h-4 w-4 shrink-0 text-primary-text" />}
                </button>
              )
            })}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  )
}

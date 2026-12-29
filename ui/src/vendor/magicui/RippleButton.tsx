// Adapted from Magic UI, MIT, copyright (c) Magic UI. See licenses/npm/magicui/LICENSE.md.
// magicuidesign/magicui@d5042d92418bbddde0cb4e89fa968b1927f10b84
// apps/www/registry/magicui/ripple-button.tsx · blob 9a323a2238b9529930423766b3661a20e3c6655f
// Use a centered wave, no DOM measurement, only one wave at a time.

import React, {
  useCallback,
  useEffect,
  useRef,
  useState,
  type MouseEvent,
} from "react"

import "./ripple.css"

interface RippleButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  /** The color of the rippling waves. */
  rippleColor?: string
  /** The time span of one ripple. */
  duration?: string
}

type RippleItem = {
  key: number
}

function toMilliseconds(duration: string) {
  const value = parseFloat(duration) || 0
  return /[\d.]s\s*$/.test(duration) ? value * 1000 : value
}

function ButtonRipple({
  ripple,
  duration,
  rippleColor,
  onDone,
}: {
  ripple: RippleItem
  duration: string
  rippleColor: string
  onDone: (key: number) => void
}) {
  useEffect(() => {
    const timeout = setTimeout(() => {
      onDone(ripple.key)
    }, toMilliseconds(duration))

    return () => {
      clearTimeout(timeout)
    }
  }, [duration, onDone, ripple.key])

  const tint = (percent: number) =>
    `color-mix(in srgb, ${rippleColor} ${percent}%, transparent)`

  return (
    <span
      aria-hidden="true" className="path-wave"
      style={
        {
          backgroundImage: `radial-gradient(closest-side, ${tint(16)}, ${tint(34)} 62%, ${tint(50)} 80%, ${tint(95)} 92%, ${tint(60)} 96%, transparent)`,
          transform: `scale(0)`,
          "--duration": duration,
        } as React.CSSProperties
      }
    />
  )
}

export const RippleButton = React.forwardRef<
  HTMLButtonElement,
  RippleButtonProps
>(
  (
    {
      className,
      children,
      rippleColor = "#ffffff",
      duration = "600ms",
      onClick,
      ...props
    },
    ref
  ) => {
    const [buttonRipples, setButtonRipples] = useState<Array<RippleItem>>([])
    const nextKeyRef = useRef(0)

    const removeRipple = useCallback((key: number) => {
      setButtonRipples((prevRipples) =>
        prevRipples.filter((ripple) => ripple.key !== key)
      )
    }, [])

    const handleClick = (event: MouseEvent<HTMLButtonElement>) => {
      if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) createRipple()
      onClick?.(event)
    }

    const createRipple = () => {
      nextKeyRef.current += 1
      setButtonRipples([{key: nextKeyRef.current}])
    }

    return (
      <button
        className={["path-ripple", className].filter(Boolean).join(" ")}
        onClick={handleClick}
        ref={ref}
        {...props}
      >
        <span>{children}</span>
        <span className="path-wave-area">
          {buttonRipples.map((ripple) => (
            <ButtonRipple
              key={ripple.key}
              duration={duration}
              onDone={removeRipple}
              ripple={ripple}
              rippleColor={rippleColor}
            />
          ))}
        </span>
      </button>
    )
  }
)

RippleButton.displayName = "RippleButton"

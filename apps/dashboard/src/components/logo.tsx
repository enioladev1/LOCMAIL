/**
 * The LOC MAIL mark: an L and an M locked together. The same shapes are in
 * `public/favicon.svg`, from which the desktop icons are generated.
 */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden="true" focusable="false">
      <rect width="64" height="64" rx="15" className="fill-primary" />
      <g
        className="fill-primary-foreground stroke-primary-foreground"
        strokeWidth="1.6"
        strokeLinejoin="round"
      >
        <path d="M10.8 15.8H18.4V40.8H31V48.2H10.8Z" />
        <path d="M23.2 15.8H29.6L38.2 25.4L46.8 15.8H53.2V48.2H45.8V28.4L38.2 36.8L30.6 28.4V36H23.2Z" />
      </g>
    </svg>
  )
}

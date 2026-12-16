// Minimalist folder icon (SVG, not emoji; see the "AI slop" note in the
// 07/30 design audit: no emoji as a decorative element).
export default function IconePasta({ size = 13 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M1.5 3.5a1 1 0 0 1 1-1h3.2l1.2 1.5H13.5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-8.5Z" />
    </svg>
  );
}

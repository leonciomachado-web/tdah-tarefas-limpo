// Minimalist terminal icon (same line style as IconePasta), for the
// "resume in Claude Code" button.
export default function IconeTerminal({ size = 13 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M2 3.5h12a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H2a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1Z" />
      <path d="M4 6.3 6.2 8 4 9.7M8.2 10.3h3.6" />
    </svg>
  );
}

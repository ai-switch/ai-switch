/** Render trusted markdown as plain text. Never injects raw HTML. */
export function MarkdownContent({ text }: { text: string }) {
  return <pre className="whitespace-pre-wrap break-words text-[12px] text-stone-600">{text}</pre>;
}

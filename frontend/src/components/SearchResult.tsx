import type { ReactNode } from "react";
import type { SearchResult as Result } from "@oracularhades/lighthouse";

/** The snippet with the parts matching the search in bold. The server sends plain text and ranges, never HTML, so
 *  nothing from a crawled page is rendered as markup. */
function highlighted(text: string, highlights: [number, number][] = []): ReactNode[] {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const [start, end] of [...highlights].sort((a, b) => a[0] - b[0])) {
    if (start < at || end <= start || end > text.length) { continue; }
    if (start > at) { parts.push(text.slice(at, start)); }
    parts.push(<strong key={start}>{text.slice(start, end)}</strong>);
    at = end;
  }
  if (at < text.length) { parts.push(text.slice(at)); }
  return parts;
}

/** One search result: the URL, a title (or the host when the page had none), and a snippet. */
export default function SearchResult({ result }: { result: Result }) {
  let title = result.title;
  if (!title) {
    try {
      title = new URL(result.url).host;
    } catch {
      title = result.url;
    }
  }

  return (
    <div className="search_result">
      <div className="search_result_link_information">
        <p className="search_result_url min-w-0 truncate">{result.url}</p>
      </div>
      <a href={result.url} className="search_result_title hover_underline min-w-0 truncate text-[#1a0dab] visited:text-[#681da8]">{title}</a>
      <p className="search_result_description">{result.text && highlighted(result.text, result.highlights)}</p>
    </div>
  );
}

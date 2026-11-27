import type { SearchResult as Result } from "@oracularhades/lighthouse";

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
        <p className="search_result_url">{result.url}</p>
      </div>
      <a href={result.url} className="search_result_title hover_underline one_line">{title}</a>
      <p className="search_result_description">{result.text}</p>
    </div>
  );
}

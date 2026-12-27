import type { Lang, WordSummary } from "../api";
import Cover from "./Cover";
import { formatDate, other } from "../lib";
import { LangPill } from "./ui";
import { TermText, WordText } from "./Grammar";

export default function WordCard(props: { word: WordSummary; learning: Lang }) {
  return (
    <a href={`/slova/${props.word.id}`} class="word-card">
      <Cover
        id={props.word.id}
        text={props.word[props.learning].word}
        imageUrl={props.word.image_url}
        status={props.word.image_status}
        size="card"
      />
      <div class="word-card-body">
        <span class="word-card-date">{formatDate(props.word.date)}</span>
        <span class="word-card-target">
          <TermText lang={props.learning} term={props.word[props.learning]} />
        </span>
        <span class="word-card-cs">
          <WordText lang="cs" text={props.word.cs} />
        </span>
        <span style={{ "margin-top": "6px" }}>
          <LangPill lang={other(props.learning)} size="sm">
            <TermText lang={other(props.learning)} term={props.word[other(props.learning)]} />
          </LangPill>
        </span>
      </div>
    </a>
  );
}

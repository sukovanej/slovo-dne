/** The app mark: a German-blue and a Spanish-orange speech bubble. */
export default function Logo(props: { size?: number }) {
  return (
    <svg class="logo" viewBox="0 0 512 512" width={props.size ?? 32} height={props.size ?? 32} aria-hidden="true">
      <path
        d="M96 128h208a40 40 0 0 1 40 40v120a40 40 0 0 1-40 40H176l-56 48v-48h-24a40 40 0 0 1-40-40V168a40 40 0 0 1 40-40z"
        fill="#2a78d6"
      />
      <path
        d="M416 200H248a40 40 0 0 0-40 40v112a40 40 0 0 0 40 40h96l56 48v-48h16a40 40 0 0 0 40-40V240a40 40 0 0 0-40-40z"
        fill="#eb6834"
      />
      <circle cx="290" cy="296" r="14" fill="#fff" />
      <circle cx="332" cy="296" r="14" fill="#fff" />
      <circle cx="374" cy="296" r="14" fill="#fff" />
    </svg>
  );
}

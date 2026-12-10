// TSX · WebStorm Dark
interface Props {
  name: string;
  active?: boolean;
}

const limit = 42;
const greeting = "Hello, editor!";
const enabled = true;

/** Render a greeting with JSX. */
export function welcome({ name, active = enabled }: Props) {
  return (
    <section className="greeting" data-active={active}>
      <h1>{greeting}</h1>
      <p>Hello, {name}! You have {limit} messages.</p>
      <input disabled={!active} placeholder="Your name" />
    </section>
  );
}

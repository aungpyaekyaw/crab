// JavaScript · WebStorm Dark
const greeting = "Hello, editor!";
const limit = 42;
const enabled = true;
const pattern = /editor/i;

/** Format a greeting. */
export function welcome(name) {
  const message = `${greeting} ${name}`;
  console.log(message);
  return { message, enabled, count: limit };
}

welcome("World");

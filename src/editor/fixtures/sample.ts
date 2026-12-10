// TypeScript · WebStorm Dark
interface User {
  name: string;
  active: boolean;
}

const limit: number = 42;
const greeting = "Hello, editor!";
const enabled = true;

/** Format a typed greeting. */
export function welcome(user: User): string {
  return `${greeting} ${user.name}`;
}

welcome({ name: "World", active: enabled });

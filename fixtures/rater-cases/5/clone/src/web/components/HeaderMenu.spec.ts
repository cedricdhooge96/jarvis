import { HeaderMenu } from "./HeaderMenu";

test("links to the tasks and to sign out", () => {
  const links = render(HeaderMenu()).getAllByRole("link");
  expect(links.map((link) => link.getAttribute("href"))).toEqual(["/tasks", "/signout"]);
});

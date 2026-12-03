export function Mailbox(props) {
  const { address } = props.inbox;
  return <i>{address()}</i>;
}

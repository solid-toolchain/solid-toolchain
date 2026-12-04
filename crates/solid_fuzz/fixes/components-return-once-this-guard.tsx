class Circle {
  r = 1;
  isCircle(): this is Circle {
    return true;
  }
}

class Square {
  s = 1;
  isCircle(): this is Circle {
    return false;
  }
}

export function Shape(props: { shape: Circle | Square }) {
  return props.shape.isCircle() ? <i>{props.shape.r}</i> : <b>x</b>;
}

export function Guard(props: { shape: Circle | Square }) {
  if (props.shape.isCircle()) return <i>{props.shape.r}</i>;
  return <b>x</b>;
}

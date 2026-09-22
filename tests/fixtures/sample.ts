interface P { name: string; age?: number }
export class A<T> implements B { constructor(private x: T) {} get(k: string): boolean { return true; } }

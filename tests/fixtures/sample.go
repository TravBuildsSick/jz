package main
import "fmt"
// Hello says hi
func (s *Srv) Hello(name string, n int) error { fmt.Println(name, 3.5, 'c', nil, true); return s.err }
func h(a int, xs ...int) int { n := a; for _, v := range xs { n += v }; return n + a + global }

var q = GameTouchFrames()
for x in [10.0, 30.0] { q.enqueue(0,x,8); q.enqueue(2,x,8) }
for x in [10.0,30.0] { for p: Int32 in [1,0,2] { let e=q.next()!; precondition(e.phase==p && e.x==x) } }
precondition(q.next()==nil)
q.enqueue(0,1,2); q.enqueue(3,1,2); precondition(q.next()?.phase==3 && q.next()==nil)
print("tap frame checks passed")

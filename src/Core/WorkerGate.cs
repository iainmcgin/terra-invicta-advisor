using System;
using System.Collections.Generic;

namespace TerraInvictaAdvisor.Core
{
    // Says whether the game can be running its own code on another thread. The game marks an owner
    // before it starts such a worker, and clears the mark after the worker has ended.
    //
    // The game forgets a running worker when a save is loaded, and leaves the mark set. The worker
    // holds its owner until it ends, so an owner counts until the garbage collector has taken it.
    public sealed class WorkerGate<TOwner> where TOwner : class
    {
        private readonly Func<IReadOnlyList<TOwner>> owners;
        private readonly Func<TOwner, bool> isMarked;

        // Every owner seen so far that may still exist. Weak, or the gate itself would keep them.
        private readonly List<WeakReference<TOwner>> seen = new List<WeakReference<TOwner>>();
        private WeakReference<IReadOnlyList<TOwner>> last;
        private bool missedSome;

        // `owners` returns the same list until a campaign is unloaded, and null outside one. Both
        // functions run while a worker does, so they may only read fields.
        public WorkerGate(Func<IReadOnlyList<TOwner>> owners, Func<TOwner, bool> isMarked)
        {
            this.owners = owners;
            this.isMarked = isMarked;
        }

        // Call on every frame, before anything of the game is read. A failure counts as closed. It is
        // not reported, because a report could say what the game is doing.
        public bool IsOpen()
        {
            try
            {
                Watch(owners());
                return !AnyMarked() && !missedSome;
            }
            catch (Exception)
            {
                return false;
            }
        }

        // Call before the first IsOpen, and after a time without calls. An owner that came and went
        // unseen can have a worker still running, and nothing tells when that ends. So unless there
        // was none, the gate stays closed for good.
        public void Resume(Func<bool> noneSoFar)
        {
            try
            {
                if (!noneSoFar() && !IsLast(owners())) missedSome = true;
            }
            catch (Exception)
            {
                missedSome = true;
            }
        }

        private void Watch(IReadOnlyList<TOwner> now)
        {
            if (now == null || IsLast(now)) return;
            foreach (TOwner owner in now)
            {
                if (owner != null) seen.Add(new WeakReference<TOwner>(owner));
            }
            last = new WeakReference<IReadOnlyList<TOwner>>(now);
        }

        private bool IsLast(IReadOnlyList<TOwner> now)
        {
            IReadOnlyList<TOwner> before;
            return now != null && last != null && last.TryGetTarget(out before) && ReferenceEquals(before, now);
        }

        private bool AnyMarked()
        {
            bool any = false;
            for (int i = seen.Count - 1; i >= 0; i--)
            {
                TOwner owner;
                if (!seen[i].TryGetTarget(out owner)) seen.RemoveAt(i);
                else if (isMarked(owner)) any = true;
            }
            return any;
        }
    }
}
